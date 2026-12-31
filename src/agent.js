/**
 * The agent: looks, asks the AI, acts, checks, and remembers what worked.
 */
import { createHash } from 'node:crypto';
import { FAST, makeAI, STRONG, usable } from './ai.js';
import { Browser } from './engine.js';
import { Guard } from './guard.js';
import { BUDGET } from './notes.js';
import { ANSWER, CHECK, CHECK_REFUSED, CHECK_SCHEMA, FORM, SYSTEM, turn } from './prompt.js';
import { parse, tell } from './say.js';
import { Session } from './session.js';
import { cut } from './text.js';
import { Trails, varsQuestion } from './trail.js';

/**
 * @typedef {object} Options
 * @property {string} [start] address to begin at
 * @property {'lightpanda'|'chrome'} [engine]
 * @property {Browser} [browser] a browser that is already running
 * @property {import('./engine.js').Page} [page] a page that is already open
 * @property {object} [state] a saved sign-in, from page.saveState()
 * @property {object|string} [ai] the AI for normal steps, or the name of a model
 * @property {object|string|false} [strong] the AI that takes over when the first one is stuck
 * @property {number} [budget] tokens per page
 * @property {number} [maxSteps] how often the AI may be asked for the next step, 40 if not set
 * @property {number} [maxCost] in dollars
 * @property {string[]} [only] websites it may visit
 * @property {Record<string, string | {value: string, site: string}>} [secrets]
 * @property {'ask'|'all'|'none'} [allow] paying, deleting, sending and uploading files that the task does not name
 * @property {(q: {what: string, why: string, url: string}) => Promise<boolean>} [confirm] asks a person about a risky action
 * @property {(question: string) => Promise<string>} [answer] answers a question of the agent
 * @property {object} [schema] JSON schema for the final answer
 * @property {Trails|false} [trails] memory
 * @property {boolean} [check] let the AI check the result before it counts
 * @property {(s: Session) => Promise<{text: string, whole: boolean, seen?: number, controls?: number, left?: string}>} [view] shows the AI something else than the notes
 * @property {string} [system] tells the AI how to read that
 * @property {(event: object) => void} [on] progress
 * @property {AbortSignal} [signal]
 */

/**
 * @typedef {object} Result
 * @property {boolean} ok
 * @property {string} answer
 * @property {string} [why] what went wrong, if it is not ok
 * @property {string} [question] what the agent needs to know from a person
 * @property {any} [data] the answer in the form of your schema
 * @property {boolean} [sure] did the check agree?
 * @property {string} url where it ended
 * @property {number} turns
 * @property {number} actions
 * @property {{calls: number, in: number, out: number, cost: number}} spent tokens and dollars
 * @property {number} ms
 * @property {boolean} known was the way known from before?
 * @property {object | null} route what was learned
 * @property {object} trace everything, for the replay
 */

const asAI = (x, or) => (x === false ? null : typeof x === 'string' ? makeAI(x) : x || makeAI(or));

/** Does one task and returns what came of it. @param {string} goal @param {Options} [o] @returns {Promise<Result>} */
export async function run(goal, o = {}) { return new Agent(o).run(goal); }

export class Agent {
  /** @param {Options} o */
  constructor(o = {}) {
    this.o = o;
    this.ai = asAI(o.ai, FAST);
    // Somebody who only has an AI on their own computer gets along without the stronger one.
    this.strong = asAI(o.strong ?? (usable(STRONG) ? undefined : false), STRONG);
    this.trails = o.trails === false ? null : o.trails || new Trails();
    this.on = o.on || (() => {});
    /** Which form the answer shall have. */
    this.tag = o.schema ? createHash('sha256').update(JSON.stringify(o.schema)).digest('hex').slice(0, 12) : '';
  }

  /** @param {string} goal @returns {Promise<Result>} */
  async run(goal) {
    const { o } = this;
    const own = !o.page && !o.browser;
    const browser = o.page ? o.page.browser : o.browser || await Browser.launch({ browser: o.engine, say: (m) => this.on({ type: 'info', text: m }) });
    const page = o.page || await browser.newPage({ state: o.state });
    const guard = new Guard({ goal, ...o, ask: o.confirm, start: o.start || (await page.where()).url });
    const s = new Session(page, { goal, start: o.start, guard, trails: this.trails, on: this.on });
    Object.assign(s, { turns: 0, spent: { calls: 0, in: 0, out: 0, cost: 0 }, extra: '', order: '', hint: '', trouble: 0, strongFor: 0, seen: new Map(), doubts: 0, gaveUp: false });
    // Whoever says stop means now, and not when the page has loaded.
    const stop = () => page.halt('stopped');
    o.signal?.addEventListener('abort', stop, { once: true });
    if (o.signal?.aborted) stop();
    try {
      if (o.start) { this.on({ type: 'open', url: o.start }); await page.goto(o.start); }
      await s.see();
      const off = guard.address(s.where.url);
      if (off) return await this.#finish(s, { ok: false, answer: '', why: off });
      s.startUrl = s.where.url;
      return await this.#finish(s, await this.#replay(s) || await this.#explore(s));
    } catch (e) {
      if (e.final) throw e;
      return await this.#finish(s, { ok: false, answer: '', why: o.signal?.aborted ? 'stopped' : e.message });
    } finally {
      o.signal?.removeEventListener('abort', stop);
      page.halt();
      if (!o.page) await page.close();
      if (own) await browser.close();
    }
  }

  async #ask(s, ai, q) {
    if (this.o.maxCost && s.spent.cost >= this.o.maxCost) throw new Error(`the limit of $${this.o.maxCost} is used up`);
    const a = await ai.ask({ signal: this.o.signal, ...q });
    s.spent.calls++;
    for (const k of ['in', 'out', 'cost']) s.spent[k] += a[k] || 0;
    return a;
  }

  // ------------------------------------------------------------- the normal way

  async #explore(s) {
    const max = this.o.maxSteps || 40;
    while (s.turns < max) { const end = await this.#turn(s); if (end) return end; }
    return { ok: false, answer: '', why: `it was not finished after ${max} steps` };
  }

  /** One round: show the page, ask, act. With `one`, only a single action is carried out. */
  async #turn(s, one = false) {
    const { o } = this;
    s.turns++;
    const helped = s.strongFor > 0;
    const view = o.view ? await o.view(s) : await s.view({ budget: (o.budget || BUDGET) * (helped ? 1.8 : 1) });

    // The same page again and again, or one failure after the other? Then the stronger AI takes over for a while.
    const key = `${s.where.url}|${view.text.replace(/\[\d+\]/g, '')}`;
    s.seen.set(key, (s.seen.get(key) || 0) + 1);
    const again = s.seen.get(key);
    if (again > 7) return { ok: false, answer: '', why: 'it went round in circles' };
    if (!helped && this.strong && (s.trouble >= 2 || again === 4)) {
      s.strongFor = 4;
      s.trouble = 0;
      this.on({ type: 'info', text: `Stuck, so ${this.strong.model} takes over for a few steps.` });
      s.turns--;
      s.seen.set(key, again - 1);
      return this.#turn(s, one);
    }
    const ai = helped && this.strong ? this.strong : this.ai;
    if (helped) s.strongFor--;

    const extra = [
      s.hint, s.order, s.extra,
      s.guard.names().length ? `Secrets you may type, written exactly like this: ${s.guard.names().map((n) => `{{${n}}}`).join(' ')}` : '',
      o.answer ? 'If only the person can know something you need, write: ask <question>' : '',
      s.where.wall ? 'This website asks visitors to prove they are human. Do not try to get around that. Use another website, or fail.' : '',
    ].filter(Boolean).join('\n');
    const text = turn({ goal: s.goal, history: s.told, notes: s.remembered, where: { title: s.title(), url: s.url() }, view, extra });
    // A secret that can be read on the page would be on a picture of it, too.
    const bare = s.guard.names().some((name) => s.snap.nodes.some((n) => `${n.t} ${n.n} ${n.v}`.includes(`{{${name}}}`)));
    // What is painted on a canvas can only be seen. The reader leaves a line in its place.
    const painted = s.snap.nodes.some((n) => n.t?.startsWith('[canvas:'));
    const picture = s.page.browser.kind === 'chrome' && !bare && (painted || helped);
    const a = await this.#ask(s, ai, { system: o.system || SYSTEM, text, images: picture ? [await s.page.screenshot()] : undefined, effort: helped ? 'medium' : undefined });
    const plan = parse(a.text);
    const entry = s.record({ view: view.text, whole: view.whole, shown: view.seen, of: view.controls, left: view.left, extra, said: a.text, model: ai.model, in: a.in, out: a.out, cost: a.cost, ms: a.ms });
    if (plan.note) s.remembered.push(cut(plan.note, 400));
    Object.assign(s, { extra: '', look: plan.next, wide: false });
    this.on({ type: 'think', turn: s.turns, model: ai.model, tokens: a.in, text: plan.do.map((c) => tell(c)).join(', ') });
    if (!plan.do.length) { s.extra = 'Your last reply had no command in it. Reply with commands only.'; s.trouble++; return null; }

    const had = new Set(s.snap.nodes.map((n) => n.i));
    let k = 0;
    for (; k < plan.do.length; k++) {
      const next = plan.do[k + 1];
      const cmd = await s.meant(plan.do[k], next);
      if (cmd.verb === 'done' || cmd.verb === 'fail') return this.#judge(s, cmd);
      if (cmd.verb === 'ask') {
        const reply = o.answer ? await o.answer(cmd.value) : '';
        if (!reply) return { ok: false, answer: '', why: `it needs to know: ${cmd.value}`, question: cmd.value };
        s.remembered.push(`You asked "${cut(cmd.value, 100)}" and the person said: ${cut(reply, 300)}`);
        return null;
      }
      if (cmd.verb === 'find') {
        s.look = cmd.value;
        s.wide = true;
        s.extra = view.whole ? `The notes already show the whole page. There is nothing more about "${cmd.value}" on it.` : `You searched this page for "${cmd.value}". The notes now show what fits best.`;
        s.told.push(tell(cmd));
        entry.did.push({ say: tell(cmd), ok: true });
        return null;
      }
      const r = await s.act(cmd, view);
      entry.did.push({ say: s.told.at(-1), ok: r.ok, idle: Boolean(r.idle), i: r.node?.i });
      if (r.text) { s.extra = `About "${cmd.value}" this page says:\n"""\n${s.guard.hide(r.text)}\n"""`; return null; }
      s.trouble = r.ok && !r.idle ? 0 : s.trouble + 1;
      if (!r.ok || r.moved || r.idle || one) { k++; break; }
      if (next && surprise(cmd, next, r, had)) { k++; break; }
    }
    const rest = plan.do.slice(k).filter((c) => !/^(done|fail)$/.test(c.verb));
    if (rest.length && !one) s.extra = `Because of what happened, this was not carried out: ${rest.map((c) => tell(c)).join(', ')}.`;
    return null;
  }

  /** Is it really done? A second look, with the task in one hand and the page in the other. */
  async #judge(s, cmd) {
    // A step that needs a yes from the person, and did not get one. No other AI can help with that either.
    const no = s.guard.asked.findLast((q) => !q.yes);
    if (cmd.verb === 'fail') {
      // Giving up is only accepted from the stronger AI.
      if (!(no && s.trouble) && this.strong && s.strongFor <= 0 && !s.gaveUp) { Object.assign(s, { gaveUp: true, strongFor: 5, extra: `Another AI wanted to give up here because: ${cut(cmd.value || 'no reason', 300)}. See if there is a way.` }); return null; }
      return { ok: false, answer: '', why: cmd.value || 'it gave up' };
    }
    if (this.o.check === false) return { ok: true, answer: cmd.value };
    if (s.doubts >= 2) return { ok: false, answer: cmd.value, sure: false, why: `it says it is done, but the check does not agree: ${s.missing}` };
    const ai = s.doubts && this.strong ? this.strong : this.ai;
    const more = `${s.guard.names().length ? `\nSECRETS: ${s.guard.names().map((n) => `{{${n}}}`).join(' and ')} is written here instead of the real one. The page got the real one, and nobody may see it.\n` : ''}${no ? `\nNOT ALLOWED: ${no.what}. This ${no.why}, and only the person can say yes to it. It was right not to look for a way around that. Set "only_that" to true if nothing else is missing.\n` : ''}`;
    const a = await this.#ask(s, ai, { system: CHECK, schema: no ? CHECK_REFUSED : CHECK_SCHEMA, text: `TASK: ${s.goal}\n${more}\nWHAT WAS DONE:\n${s.told.map((h, i) => `${i + 1}. ${h}`).join('\n') || 'nothing'}\n${s.remembered.length ? `\nREMEMBERED FROM EARLIER PAGES:\n${s.remembered.join('\n')}\n` : ''}\nANSWER OF THE AGENT: ${cmd.value || '(none, it says the task is done)'}\n\nTHE PAGE NOW: ${s.title()} (${s.url()})\n"""\n${s.text(`${s.goal} ${cmd.value}`, s.doubts ? 2500 : 1000)}\n"""` });
    s.record({ kind: 'check', said: a.json.done ? 'The check agrees.' : `The check says: ${a.json.missing}`, model: ai.model, in: a.in, out: a.out, cost: a.cost, ms: a.ms });
    if (a.json.done) return { ok: true, answer: cmd.value, sure: true };
    if (no && a.json.only_that) return { ok: false, answer: '', why: `this needs a yes from you: ${no.what}. It ${no.why}` };
    s.doubts++;
    s.missing = a.json.missing;
    s.extra = `You said the task was done${cmd.value ? ` with the answer "${cut(cmd.value, 160)}"` : ''}. A check says something is missing: ${a.json.missing}\nIf you are sure that it is right, say done again.`;
    this.on({ type: 'info', text: `Not finished yet: ${a.json.missing}` });
    return null;
  }

  // ----------------------------------------------------------- the known way

  /** Walks a remembered route. The AI is only asked where the website has changed or a choice has to be made. */
  async #replay(s) {
    const { way, hint } = await s.recall((q) => this.#ask(s, this.ai, q));
    s.hint = hint;
    if (!way) return null;
    this.on({ type: 'info', text: `I have done this here before (${way.route.steps.length} ${way.route.steps.length === 1 ? 'step' : 'steps'}).` });
    for (let halt = await s.walk(); halt; halt = await s.walk()) {
      if (halt.why === 'gone' || way.healed > 3) return null;
      // The AI does this one step, then the route goes on.
      s.order = halt.order;
      const n0 = s.acts.length;
      let end = null;
      for (let i = 0; i < 5 && !end && !s.acts.slice(n0).some((a) => a.ok && !a.idle && !/^(scroll|hover|wait|read)$/.test(a.cmd.verb)); i++) end = await this.#turn(s, true);
      s.order = '';
      if (end) return end;
    }
    if (way.route.answers) {
      const last = s.answer();
      // The page is the one of today, only nobody has to search it.
      if (last?.sure) return { ok: true, answer: last.answer, sure: true, ...(last.data !== undefined && way.route.at.tag === this.tag ? { data: last.data } : {}) };
      const a = await this.#ask(s, this.ai, { system: ANSWER, text: `TASK: ${s.goal}\n\nPAGE: ${s.title()}\n"""\n${s.text(s.goal, 1500, last?.words)}\n"""` });
      s.record({ said: a.text, model: this.ai.model, in: a.in, out: a.out, cost: a.cost, ms: a.ms });
      return /NOT FOUND/.test(a.text) ? null : { ok: true, answer: a.text.trim(), sure: true, read: true };
    }
    return s.arrived() ? { ok: true, answer: 'Done.', sure: true } : null;
  }

  // ------------------------------------------------------------------ the end

  async #finish(s, r) {
    const { trace, spent, guard } = s;
    let { data } = r;
    if (r.ok && this.o.schema && data === undefined) {
      const a = await this.#ask(s, this.ai, { system: FORM, schema: this.o.schema, text: `TASK: ${s.goal}\nANSWER: ${r.answer}\n${s.remembered.length ? `REMEMBERED:\n${s.remembered.join('\n')}\n` : ''}PAGE: ${s.title()}\n"""\n${s.text(`${s.goal} ${r.answer}`, 1800)}\n"""` });
      data = a.json;
    }
    const route = await this.#learn(s, r, data).catch(() => null);
    Object.assign(trace, { result: { ok: r.ok, answer: guard.hide(r.answer), why: r.why, data }, spent, ms: Date.now() - s.t0, flagged: guard.flagged, asked: guard.asked });
    const out = {
      ok: r.ok, answer: trace.result.answer, ...(r.why ? { why: r.why } : {}), ...(r.question ? { question: r.question } : {}), ...(data !== undefined ? { data } : {}), ...(r.sure !== undefined ? { sure: r.sure } : {}),
      url: guard.hide(s.where?.url), turns: s.turns, actions: s.acts.length, spent, ms: trace.ms, known: Boolean(s.way), route, trace,
    };
    this.on({ type: 'end', ...out });
    return out;
  }

  async #learn(s, r, data) {
    // To be stopped says nothing about the way.
    if (!this.trails || !s.startUrl || this.o.signal?.aborted) return null;
    if (!r.ok || r.sure === false) { await s.failed(); return null; }
    // Only what an AI has just read is news.
    const found = (short) => ({ answer: short || r.answer, ...(data === undefined ? {} : { data, tag: this.tag }) });
    if (s.way && !s.way.healed) return s.learn(null, r.read || (data !== undefined && r.data === undefined) ? found() : null);
    if (!s.worth(r.answer)) return null;
    const vars = s.way ? { inputs: Object.entries(s.way.inputs).map(([name, value]) => ({ name, value })), answer: s.way.route.answers } : (await this.#ask(s, this.ai, varsQuestion(s.goal, r.answer))).json;
    return s.learn({ ...vars, calls: s.spent.calls, cost: s.spent.cost }, found(vars.short));
  }
}

/** Did a list open while typing? Then the AI has to see it before it goes on. */
export function surprise(cmd, next, r, had) {
  if (cmd.verb !== 'type' || cmd.enter) return false;
  const list = r.fresh.filter((n) => n.k === 'control' && !had.has(n.i) && !/clear|reset|close|show|hide/i.test(n.n || n.guess || ''));
  return Boolean(list.length) && !(next.text && list.some((n) => (n.n || '').includes(next.text)));
}
