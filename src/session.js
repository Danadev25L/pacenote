/**
 * One visit to the web: the page, what was done on it, and the memory of earlier visits.
 *
 * There is no AI in here. The agent (agent.js) thinks for itself, the MCP server (mcp.js)
 * lets another AI think. Both drive through this class, so both remember the way.
 */
import { Hands } from './act.js';
import { BUDGET, notes, rowLabel } from './notes.js';
import { outline } from './outline.js';
import { remember, reread } from './place.js';
import { signs } from './rank.js';
import { passages } from './read.js';
import { tell } from './say.js';
import { begins, essence, explained, fillIn, level, local, pathOf, place, safe, slots, spot } from './trail.js';

/** Tasks whose right answer depends on what the page shows today. */
const DEPENDS = /\b(\w{3,}est|first|last|latest|newe?r?|best|top|most|least|any|some|random|today'?s?|tomorrow|now|current(ly)?|next|recent|available|under|over|below|above|between|than)\b/i;
const TICK = /^(checkbox|radio|switch|menuitemcheckbox|menuitemradio)$/;
const on = (n) => (n?.s || []).some((x) => x === 'checked' || x === 'on' || x === 'selected');
const calm = (t) => String(t).replace(/\d+/g, '#').toLowerCase().trim();
const differs = (a, b) => String(a ?? '').toLowerCase() !== String(b ?? '').toLowerCase();

export class Session {
  /**
   * @param {import('./engine.js').Page} page
   * @param {{goal?: string, start?: string, guard: import('./guard.js').Guard, trails?: import('./trail.js').Trails | null, on?: (event: object) => void}} o
   */
  constructor(page, { goal = '', start = '', guard, trails = null, on: say = () => {} }) {
    Object.assign(this, { page, goal, guard, trails, on: say, hands: new Hands(page, { guard }) });
    /** `told` is the history in words, `acts` the same for the machine, `facts` the same for the ranking. */
    Object.assign(this, { acts: [], told: [], facts: [], remembered: [], look: '', wide: false, before: null, old: null, way: null, t0: Date.now(), startUrl: '' });
    this.trace = { goal, start, began: new Date().toISOString(), browser: page.browser.kind, steps: [] };
  }

  /** Reads the page as it is now. */
  async see() { this.snap = await this.hands.look(); this.where = await this.page.where(); return this; }

  /** The notes about this page. */
  async view({ budget = BUDGET } = {}) {
    const known = this.trails ? (await this.trails.site(place(this.where.url))).used : null;
    return notes(this.snap, { goal: this.goal, look: this.look, history: this.facts, before: this.wide ? null : this.before, budget: budget * (this.wide ? 1.4 : 1), known });
  }

  /** What the page shows about a question, with secrets taken out. */
  text(question, budget, labels) { return this.guard.hide(passages(this.snap, question, budget, labels)); }

  title() { return this.guard.hide(this.where.title || ''); }
  url() { return this.guard.hide(this.where.url); }

  /** Writes one step into the report. */
  record(entry) { const e = { n: this.trace.steps.length + 1, url: this.url(), title: this.title(), at: Date.now() - this.t0, did: [], ...entry }; this.trace.steps.push(e); return e; }

  /**
   * Was this a free choice from what the page showed, such as one offer out of many?
   * Returns the name of what was chosen, or nothing if it was a fixed part of the website.
   */
  choice(node, o = outline(this.snap)) {
    const at = o.nodes.findIndex((n) => n.i === node.i);
    if (at < 0) return '';
    const { item, list, region } = o.info[at];
    if (region >= 0 && /^(navigation|banner|contentinfo|search)$/.test(o.nodes[region].r)) return '';
    const name = node.n || node.t || '';
    if (item >= 0 && list >= 0) {
      const rows = o.nodes.filter((n, k) => n.r === 'item' && o.info[k].list === list).length;
      const [label] = rowLabel(o, item);
      const title = label === undefined ? name : o.nodes[label].k === 'text' ? o.nodes[label].t : o.nodes[label].n;
      // A list of single short links is a menu.
      const alone = o.nodes.filter((n, k) => o.info[k].item === item && n.k !== 'box').length <= 1;
      if (rows >= 3 && !(alone && name.split(/\s+/).length <= 3 && !DEPENDS.test(this.goal))) return title || name;
    }
    if (node.k === 'control' && node.r === 'button') return '';
    const like = o.nodes.filter((n) => n.k === node.k && n.r === node.r && (n.x || '') === (node.x || '')).length;
    return like >= (node.x ? 3 : 8) && (DEPENDS.test(this.goal) || name.split(/\s+/).length > 3) ? name : '';
  }

  /** Enter sends a form. An AI that goes on filling in the same form did not mean that. */
  async meant(cmd, next) {
    if (!cmd.enter || !next || !/^(type|select|click)$/.test(next.verb)) return cmd;
    const [i, j] = [cmd, next].map((c) => c.i ?? this.snap.nodes.find((n) => n.k === 'control' && n.n === c.text)?.i);
    return i && j && await this.page.call('mates', i, j).catch(() => false) ? { ...cmd, enter: false } : cmd;
  }

  /** Carries out one command and writes down everything about it. */
  async act(cmd, view) {
    const { url } = this.where;
    const { snap } = this;
    const r = await this.hands.do(cmd, snap, { chance: view?.chance, old: this.old });
    const { node } = r;
    const o = node && (view?.outline?.nodes === snap.nodes ? view.outline : outline(snap));
    const now = node && r.snap.nodes.find((n) => n.i === node.i);
    this.acts.push({
      cmd, ok: r.ok, idle: Boolean(r.idle), moved: r.moved, print: r.print, to: r.to, url, led: r.where?.url, status: r.where?.status,
      // What stood in the field before something was typed into it.
      ...(cmd.verb === 'type' && /^(textbox|searchbox|combobox|spinbutton|password)$/.test(node?.r) ? { had: node.v || '' } : {}),
      node: node && { k: node.k, r: node.r, n: node.n, guess: node.guess, t: node.t, i: node.i },
      top: node ? Boolean(o.info[o.nodes.findIndex((n) => n.i === node.i)]?.top) : false,
      choice: node && r.ok ? this.choice(node, o) : '',
      ...(node && (TICK.test(node.r) || (!node.n && /\bswitch$/.test(node.guess))) && now ? { state: on(now) ? 'on' : 'off' } : {}),
    });
    this.told.push(this.guard.hide(r.say));
    if (r.ok && !/^(read|wait)$/.test(cmd.verb)) {
      this.facts.push({ role: node?.r, name: node ? node.n || node.t || node.guess || '' : '', i: node?.i, value: cmd.value, kind: cmd.verb });
      this.before = signs(snap);
      this.old = snap;
    }
    this.snap = r.snap;
    this.where = r.where;
    // A redirect may have led somewhere the agent must not be.
    const off = r.moved && this.guard.address(this.where.url);
    if (off) {
      await this.page.history(-1).catch(() => {});
      await this.see();
      r.ok = false;
      this.acts.at(-1).ok = false;
      this.told[this.told.length - 1] += `, but ${off}, so I went back`;
    }
    this.on({ type: 'act', ok: r.ok, idle: Boolean(r.idle), text: this.told.at(-1) });
    return r;
  }

  // ------------------------------------------------------------- the known way

  /**
   * Is there a route for this task? Sets `way` if so.
   * @param {(q: object) => Promise<{json: any}>} [ask] an AI for tasks that are only phrased differently
   * @returns {Promise<{way: object | null, hint: string}>} `hint` describes a similar task, if there is one
   */
  async recall(ask) {
    this.way = null;
    if (!this.trails) return { way: null, hint: '' };
    const site = await this.trails.site(place(this.where.url));
    const hit = this.trails.match(site, this.goal) || (ask && site.routes.length ? await this.trails.recall(site, this.goal, ask).catch(() => null) : null);
    const from = hit?.route && hit.safe ? begins(hit.route, hit.inputs, local(this.startUrl), this.goal) : '';
    if (from) { this.way = { route: hit.route, inputs: hit.inputs, from, k: 0, healed: 0, asked: 0 }; return { way: this.way, hint: '' }; }
    const like = hit?.route || hit?.near;
    return { way: null, hint: like ? `A similar task was done here before: "${like.goal}". It went like this: ${this.steps(like, like.inputs).join(', ')}.` : '' };
  }

  /** Other tasks that were done on this website and sound like this one. */
  async like(max = 3) { return this.trails && this.goal ? this.trails.near(await this.trails.site(place(this.where.url)), this.goal).slice(0, max) : []; }

  /** Takes a way that somebody has chosen for this task, with the values of today. Returns what speaks against it, if anything does. */
  take(route, inputs) {
    const missing = slots(route.goal).filter((k) => !inputs[k]);
    if (missing.length) return `Say also what to use for: ${missing.map((k) => `${k}=...`).join('; ')} (last time: ${missing.map((k) => route.inputs[k]).join('; ')})`;
    if (!safe(route, inputs)) return `This way only works for ${route.fixed.map((k) => `${k}=${route.inputs[k]}`).join('; ')}.`;
    // Next time the words of today are enough to find it.
    this.trails.alias(route, this.goal, inputs);
    this.goal = this.trace.goal = fillIn(route.goal, inputs);
    this.way = { route, inputs, from: begins(route, inputs, local(this.startUrl), this.goal) || 'start', k: 0, healed: 0, asked: 0 };
    return '';
  }

  /** The steps of a route in words. */
  steps(route, inputs) { return route.steps.map((x) => tell({ verb: x.verb, ...(x.value !== undefined ? { value: fillIn(x.value, inputs) } : {}), ...(x.enter ? { enter: true } : {}) }, fillIn(x.print?.name || x.print?.text || '', inputs))); }

  /**
   * Walks the known way as far as nobody has to think.
   * Returns nothing at its end, or `{why: 'choose' | 'lost', order}` where the next step is for the AI,
   * or `{why: 'gone'}` if there is no such page for the values of today.
   */
  async walk() {
    const { way } = this;
    const { route, inputs } = way;
    if (!way.k) {
      const here = way.from === 'here';
      const to = here ? this.startUrl : new URL(fillIn(route.start, inputs), this.where.url).href;
      if (here ? this.acts.length : local(to) !== local(this.where.url)) { await this.page.goto(to); await this.see(); }
      if (!here && this.where.status >= 400) { await this.page.goto(this.startUrl); await this.see(); this.way = null; return { why: 'gone', order: '' }; }
    }
    const others = Object.keys(route.inputs).some((k) => differs(inputs[k], route.inputs[k]));
    while (way.k < route.steps.length) {
      const step = route.steps[way.k++];
      // Written down like a wait of the AI. So a way that has to be learned anew stays as patient, whoever does the step now.
      if (step.slow) this.acts.push({ cmd: { verb: 'wait' }, ok: true, url: this.where.url });
      const cmd = { verb: step.verb, ...(step.value !== undefined ? { value: fillIn(step.value, inputs) } : {}), ...(step.enter ? { enter: true } : {}) };
      const name = fillIn(step.print?.name || step.print?.text || '', inputs);
      // An address with a number that nobody has mentioned belongs to the values of the first time.
      if (step.choose || (step.part || []).some((x) => differs(inputs[x], route.inputs[x])) || (step.verb === 'open' && others && !explained(step.value, this.goal))) {
        way.asked++;
        return { why: 'choose', order: `This task was done here before. Back then the next step was: ${tell(cmd, name)}. That was a choice for that day. Do the step that is right for the task now, and only this one step.` };
      }
      const r = await this.#repeat(step, cmd, inputs);
      if (r === 'skip') continue;
      this.record({ kind: 'known', did: [{ say: r ? this.told.at(-1) : `could not find "${name || step.print?.role}"`, ok: Boolean(r?.ok), idle: Boolean(r?.idle), i: r?.node?.i }] });
      const error = r?.ok && r.moved && this.where.status >= 400 && !step.err;
      if (r?.ok && !(r.idle && step.verb === 'click') && !error) continue;
      if (error) { this.acts.at(-1).ok = false; await this.page.history(-1).catch(() => {}); await this.see(); }
      way.healed++;
      this.on({ type: 'info', text: `The website has changed at step ${way.k}, so the AI has a look.` });
      return { why: 'lost', order: `This task was done here before. Back then the next step was: ${tell(cmd, name)}. That did not work now, the website may have changed. If the step still makes sense, find out how to do it now, and do only this one step.` };
    }
    route.uses++;
    return null;
  }

  /**
   * At the end of the known way: the answer, read where it stood last time, without an AI.
   * @returns {{sure: boolean, answer: string, data?: any, words: string, where: string, i?: number} | null}
   */
  answer() {
    const { route, inputs } = this.way;
    if (!route.at) return null;
    const r = reread(this.snap, route.at, { goal: this.goal, inputs });
    if (r.sure) this.record({ kind: 'known', did: [{ say: this.guard.hide(`read "${r.answer}" where the answer stood last time${r.where ? `, ${r.where}` : ''}`), ok: true, i: r.i }] });
    return r;
  }

  /** Did the known way end where it ended back then, without anybody having to think? */
  arrived() {
    const { route, inputs, from, healed, asked } = this.way;
    const stays = level(pathOf(new URL(fillIn(route.start, route.inputs), this.startUrl).href)) === level(fillIn(route.end.path, route.inputs));
    const end = from === 'here' && stays ? pathOf(this.startUrl) : fillIn(route.end.path, inputs);
    return !healed && !asked && level(pathOf(this.where.url)) === level(end) && calm(this.where.title) === calm(fillIn(route.end.title, inputs));
  }

  /**
   * Where somebody had to wait the first time, it may take a while again. Is it worth to go on waiting after `ms`?
   * Not if the page has settled on something else: there is something to use, and for a while nothing has changed or loaded.
   * With nothing to use it may still be checking its visitor, and from outside that can look like a standstill.
   */
  async #hopes(ms) {
    // Some requests never get an answer, so an open one does not count for ever.
    const idle = this.page.requests.some((r) => !r.status && !r.failed) ? 15000 : 8000;
    return ms < 30000 && (ms < idle || !this.snap.nodes.some((n) => n.k === 'control') || !await this.page.settle({ timeout: 100, idle }));
  }

  /** Repeats one remembered step without asking. Returns nothing if its control is not there. */
  async #repeat(step, cmd, inputs) {
    if (!step.print) return this.act(cmd);
    const t0 = Date.now();
    let n = null;
    let to = null;
    for (let i = 0; !n && (i < 3 || (step.slow && await this.#hopes(Date.now() - t0))); i++) {
      if (i) { if (step.slow) await this.page.rest(300); await this.page.settle({ timeout: 1500, idle: 400 }); await this.see(); }
      n = spot(step.print, this.snap, inputs, step.print.css ? await this.page.call('locate', step.print.css) : 0);
      if (step.to) { to = spot(step.to, this.snap, inputs, step.to.css ? await this.page.call('locate', step.to.css) : 0); if (!to) n = null; }
      if (step.maybe) break;
    }
    // A cookie banner that does not come back is no problem.
    if (!n) return step.maybe ? 'skip' : null;
    // A box that is already ticked must not be clicked again.
    if (step.state && step.verb === 'click' && (step.state === 'on') === on(n)) return 'skip';
    return this.act({ ...cmd, i: n.i, ...(to ? { to: { i: to.i } } : {}) });
  }

  // ------------------------------------------------------------------ learning

  /** Writes down that the known way was used. */
  async keep() { await this.trails.save(await this.trails.site(place(this.startUrl))); }

  /** Is there anything worth remembering? */
  worth(answer) { return Boolean(this.trails && this.startUrl && (essence(this.acts, answer).length || answer)); }

  /** A route that led nowhere. The second time it is forgotten. */
  async failed() {
    if (!this.way || !this.trails) return;
    const site = await this.trails.site(place(this.startUrl));
    const { route } = this.way;
    route.fails = (route.fails || 0) + 1;
    if (route.fails > 1) this.trails.forget(site, route);
    await this.trails.save(site);
  }

  /**
   * Remembers how it was done, and where the answer stood.
   * @param {{inputs: {name: string, value: string}[], answer: boolean, calls?: number, cost?: number} | null} vars the parts of the task that can change, or nothing if only the use of the known route counts
   * @param {{answer: string, data?: any, tag?: string} | null} [found] what an AI read on the last page, as short as possible
   */
  async learn(vars, found = null) {
    const { trails } = this;
    const site = await trails.site(place(this.startUrl));
    for (const a of this.acts.filter((x) => x.ok && !x.idle)) trails.used(await trails.site(place(a.url)), [a]);
    let route = null;
    if (vars) {
      if (this.way) trails.forget(site, this.way.route);
      route = trails.learn(site, { goal: this.goal, start: local(this.startUrl), acts: this.acts, end: { url: this.where.url, title: this.where.title || '', snap: this.snap }, answers: vars.answer, ...found, old: this.way?.route.at, vars: vars.inputs, cost: vars.cost, calls: vars.calls });
      const was = this.way?.route;
      if (route && was?.also && slots(was.goal).sort().join() === slots(route.goal).sort().join()) route.also = was.also;
    } else if (found && this.way) {
      const { route: r, inputs } = this.way;
      const at = remember(this.snap, found.answer, { goal: this.goal, inputs, data: found.data, tag: found.tag, old: r.at });
      if (at) r.at = at; else delete r.at;
    }
    // Pages may show a password. It must not end up in a file.
    for (const r of [route, this.way?.route]) if (r?.at) r.at = JSON.parse(this.guard.hide(JSON.stringify(r.at)));
    for (const at of new Set([place(this.startUrl), ...this.acts.map((a) => place(a.url))])) await trails.save(await trails.site(at));
    return route;
  }
}
