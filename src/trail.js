/**
 * Trails: what worked is remembered, so the second time costs next to nothing.
 *
 * A finished task becomes a route: a list of steps, each with a description of its control
 * that survives small changes of the page. The parts of the task that can vary ("Lisbon",
 * "2 people") become inputs, so the same route serves other cities and other numbers.
 *
 * A step is only repeated without asking if the task or the website itself explains it.
 * "Add to cart" next to the product that was asked for: yes. The cheapest offer of that
 * day: no, the AI has to look again.
 */
import { mkdir, readFile, rename, writeFile } from 'node:fs/promises';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { DATE_FORMS } from './dates.js';
import { host, isPrivate } from './guard.js';
import { outline, textBelow } from './outline.js';
import { remember, shows } from './place.js';
import { cut } from './text.js';
import { close, groups, keys } from './words.js';

export const home = () => process.env.PACENOTE_HOME || join(homedir(), '.pacenote');
const flat = (s) => String(s ?? '').toLowerCase().replace(/[\s\u00a0]+/g, ' ').trim();
const bare = (s) => flat(s).replace(/[.,;:!?()"'“”‘’]/g, '');
/** Names often carry a number that changes, such as "Cart (3)". */
const still = (s) => flat(s).replace(/\d+([.,]\d+)*/g, '#');
const esc = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
const uniq = (l) => [...new Set(l)];

/** How a value looks inside an address: green tea, green%20tea, green+tea, green-tea, Green_tea. */
const FORMS = { url: (v) => encodeURIComponent(v), plus: (v) => encodeURIComponent(v).replace(/%20/g, '+'), dash: (v) => v.replace(/\s+/g, '-'), low: (v) => v.toLowerCase().replace(/\s+/g, '-'), under: (v) => v.replace(/\s+/g, '_') };
const ALL_FORMS = { ...FORMS, ...DATE_FORMS };
const SLOT = /(?<!\{)\{(\w+?)(?::(\w+))?\}(?!\})/g;

/** Puts today's values into a remembered text. `{{name}}` is a secret and stays as it is. */
export const fillIn = (text, inputs) => String(text ?? '').replace(SLOT, (m, k, form) => (inputs[k] === undefined ? m : ALL_FORMS[form]?.(inputs[k]) || inputs[k]));
export const slots = (text) => uniq([...String(text ?? '').matchAll(SLOT)].map((m) => m[1]));

/** Two apps on the same computer are two places. */
export const place = (url) => { const h = host(url); try { return isPrivate(h) && new URL(url).port ? `${h}:${new URL(url).port}` : h; } catch { return h; } };
export const pathOf = (url) => { try { return new URL(url).pathname.replace(/\d{3,}|[0-9a-f-]{16,}/gi, '#'); } catch { return ''; } };

/** What only tracks or counts visitors, what only turns pages, and what says nothing about a task. */
const NOISE = /^(utm_\w*|gclid|fbclid|msclkid|_ga|ref|ref_\w*|sid|phpsessid|jsessionid|session\w*|csrf\w*|t|ts)$/i;
const PAGING = /^(page|p|limit|per_?page|size|rows|offset|start|sort|order|view|tab|v|version)$/i;
const PLAIN = new Set('index html htm php asp aspx jsp home main default start app search find result searchresult query login logon signin account user wiki page web site'.split(' '));
const SITE = /^(?:[a-z][a-z0-9+.-]*:\/\/[^/?#]*|[\w-]+(?:\.[\w-]+)+(?::\d+)?(?=[/?#]|$))/i;

/** An address without its website, and without what only tracks visitors. */
export function local(url) {
  try {
    const u = new URL(url);
    for (const k of [...u.searchParams.keys()]) if (NOISE.test(k)) u.searchParams.delete(k);
    // Some apps keep the page they show behind the #.
    return u.pathname + u.search + (/^#!?\/./.test(u.hash) ? u.hash : '');
  } catch { return '/'; }
}
/** Two ways to write the same address. */
export const level = (path) => { let t = path; try { t = decodeURIComponent(path); } catch { /* as it is */ } return t.toLowerCase().replace(/index\.\w+$/, '').replace(/\/$/, ''); };

/**
 * Can this address be read out of the task? "/product/8842" cannot be read out of "What does it cost?".
 * It says something of its own, so the same words may mean another product next time.
 */
export function explained(address, goal) {
  const [path, query = ''] = String(address).replace(SITE, '').replace(SLOT, ' ').split(/\?([\s\S]*)/);
  let text = [path, ...[...new URLSearchParams(query)].filter(([k, v]) => !PAGING.test(k) && !/^[01]?$/.test(v)).map(([, v]) => v)].join(' ');
  try { text = decodeURIComponent(text); } catch { /* as it is */ }
  const said = new Set(String(goal).match(/\d+/g) || []);
  if ((text.match(/\d+/g) || []).some((d) => !said.has(d))) return false;
  const about = keys(goal);
  return slots(address).length > 0 || keys(text, true).every((w) => w.length < 3 || PLAIN.has(w) || about.some((x) => close(w, x) > 0.8));
}

/**
 * Where does this way begin today? On the page that is open (`here`), at its own `start`, or nowhere,
 * because it once began on a page that the task alone does not lead to.
 */
export function begins(route, inputs, here, goal) {
  if (level(fillIn(route.start, inputs)) === level(here) || !explained(here, goal)) return 'here';
  return explained(route.start, goal) ? 'start' : '';
}

/** Share of the words of `text` that the word list explains. */
function covered(text, list) {
  const mine = uniq(keys(text));
  if (!mine.length) return 1;
  return mine.filter((w) => list.some((x) => x === w || close(w, x) > 0.8)).length / mine.length;
}

const JOIN = /\b(and|then|or|but|after|before|und|dann|oder|et|puis|ou|y|luego|e|poi)\b/i;

const GAP = '[^\\p{L}\\p{N}]';
const LITTLE = /^(the|an?|please|kindly|just|also|then)$/i;

/** One piece of a pattern, forgiving other commas and little words. Next to a value nothing is forgiven, or the value would change. */
function loosely(text, first, last) {
  const lead = first ? '' : /^[^\p{L}\p{N}]*/u.exec(text)[0];
  const tail = last ? '' : /[^\p{L}\p{N}]*$/u.exec(text)[0];
  const list = text.match(/[\p{L}\p{N}]+/gu) || [];
  const keep = list.filter((w, k) => !(LITTLE.test(w) && (k || first) && (k < list.length - 1 || last)));
  if (!keep.length) return esc(text);
  const more = `(?:(?:the|an?|please|kindly|just|also|then)${GAP}+)*`;
  return `${first ? `${GAP}*${more}` : esc(lead)}${keep.map(esc).join(`${GAP}+${more}`)}${last ? `${GAP}*` : esc(tail)}`;
}

/** Does this task fit the pattern of a route? "Add {item} to the cart" fits "add tea to the cart", and "please add tea to cart". */
export function fits(pattern, goal, first = {}) {
  const text = String(goal).replace(/[\s\u00a0]+/g, ' ').trim();
  const parts = flat(pattern).replace(/[.!?]+$/, '').split(/\{(\w+)\}/);
  for (const piece of [esc, loosely]) {
    const names = [];
    const body = parts.map((part, i) => {
      if (i % 2 === 0) return part ? piece(part, i === 0, i === parts.length - 1) : '';
      const at = names.indexOf(part);
      if (at < 0) names.push(part);
      return at < 0 ? '(.+?)' : `(?:\\${at + 1})`;
    }).join('');
    const m = new RegExp(`^${body}[.!?]*$`, 'iu').exec(text);
    if (!m) continue;
    const inputs = Object.fromEntries(names.map((n, i) => [n, m[i + 1].trim()]));
    // "Search for {what}" must not swallow "tea and then buy the first one".
    if (Object.entries(inputs).every(([k, v]) => { const was = first[k] ?? ''; return (!JOIN.test(v) || JOIN.test(was)) && v.split(' ').length <= Math.max(5, 2 * was.split(' ').length + 1); })) return inputs;
  }
  return null;
}

const whole = (v) => new RegExp(`(?<![\\p{L}\\p{N}{])${esc(v)}(?![\\p{L}\\p{N}}])`, 'gu');

/** The task with names in place of its values. A lone "2" that stands there twice could mean two things, so it stays. */
function pattern(goal, values) {
  let text = goal;
  const inputs = {};
  for (const [k, v] of [...values].sort((a, b) => b[1].length - a[1].length)) {
    const n = v && k && !inputs[k] ? (text.match(whole(v)) || []).length : 0;
    if (!n || (n > 1 && (v.length < 3 || /^\d+$/.test(v)))) continue;
    inputs[k] = v;
    text = text.replace(whole(v), () => `{${k}}`);
  }
  return { text, inputs };
}

/**
 * Finds the control of a remembered step on the page as it is today.
 * @param {object} print the remembered description
 * @param {object} snap
 * @param {Record<string, string>} inputs
 * @param {number} [byPath] the number of the element that stands at the remembered place now
 */
export function spot(print, snap, inputs = {}, byPath = 0) {
  const same = (a, b) => { let i = 0; while (i < a.length && a[i] === b[i]) i++; return i; };
  const o = outline(snap);
  const said = String(print.name || print.text || '');
  const want = bare(fillIn(said, inputs));
  // "flask 2026-02-19 A simple framework" is the one for flask, although for requests the rest was different: up to there, and a bit further, both read the same.
  const head = slots(said).length ? still(bare(fillIn(said.slice(0, said.indexOf('}') + 1), inputs))).length + 5 : Infinity;
  const hints = new Set(keys(print.hints || '').filter((w) => w.length > 2));
  const row = keys(fillIn(print.row, inputs).replace(/\d+/g, ' '));
  const rowInputs = slots(print.row).map((k) => flat(inputs[k])).filter(Boolean);
  const best = [];
  o.nodes.forEach((n, at) => {
    if (!n.i || (print.kind === 'control' && n.k !== 'control')) return;
    const name = bare(n.k === 'text' ? n.t : n.n);
    let s = 0;
    if (want) {
      if (name === want) s += 5;
      else if (still(name) === still(want) && !/^\d+$/.test(want)) s += 4.5;
      else if (name && (name.startsWith(want) || want.startsWith(name)) && Math.min(name.length, want.length) > 3) s += 3;
      else if (same(still(name), still(want)) > head) s += 4;
      else { const a = keys(want); const b = new Set(keys(name)); const part = a.length ? a.filter((w) => b.has(w)).length / Math.max(a.length, b.size) : 0; s += part >= 0.6 ? 3 * part : -3; }
    } else if (name) s -= 2;
    if (n.r === print.role || (n.k === 'text' && print.kind === 'text')) s += 2;
    const { section, item } = o.info[at];
    if (print.section && section >= 0 && still(o.nodes[section].n) === still(fillIn(print.section, inputs))) s += 1.5;
    if (hints.size && n.x) { const mine = keys(n.x).filter((w) => w.length > 2); s += 2 * (mine.filter((w) => hints.has(w)).length / Math.max(hints.size, new Set(mine).size, 1)); }
    // The right "Add" button among twenty: its row must be the row that is meant, wherever it stands today.
    let sameRow = true;
    if (row.length > 1 && item >= 0) {
      const text = flat(textBelow(o, item, 600));
      const have = new Set(keys(text));
      sameRow = rowInputs.length ? rowInputs.every((v) => text.includes(v)) : row.filter((w) => have.has(w)).length / row.length >= 0.6;
      s += sameRow ? 3 : -6;
    }
    if (n.i === byPath && sameRow) s += 2;
    if (s >= 5) best.push({ n, s });
  });
  best.sort((a, b) => b.s - a.s);
  if (!best.length || best[0].s < 6.5) return null;
  // Two equally good candidates mean we do not know.
  return best[1] && best[0].s - best[1].s < 0.4 && best[1].n.i !== best[0].n.i ? null : best[0].n;
}

/** Links that do something instead of leading somewhere. */
const DOES = /\b(add|buy|book|order|sign|log|join|subscribe|apply|select|choose|set|switch|change|use|save|remove|delete|send|submit|confirm|start|stop|follow|vote|like)\b/i;
/** Steps that only look around: addresses, links, and a search whose words end up in the address. */
const looks = ({ cmd, moved, print, led }) => cmd.verb === 'open' || Boolean(moved && ((cmd.verb === 'click' && print?.role === 'link' && !DOES.test(print.name)) || (cmd.verb === 'type' && cmd.enter && [...new URL(led).searchParams.values()].some((v) => flat(v) === flat(cmd.value)))));

/**
 * Keeps only the steps that mattered: no failures, no dead ends, no corrections, no detours.
 * @param {object[]} acts
 * @param {boolean} [asks] was the task only to find something out?
 */
export function essence(acts, asks = false) {
  const out = [];
  let slow = false;
  for (const a of acts) {
    if (a.ok && a.cmd.verb === 'wait') slow = true;
    if (!a.ok || a.idle || /^(find|read|wait|note|scroll|hover|reload|forward)$/.test(a.cmd.verb)) continue;
    if (a.cmd.verb === 'back') { for (let i = out.length - 1; i >= 0; i--) { const x = out.splice(i, 1)[0]; if (x.moved) break; } continue; }
    // Clicking into a field first and typing then is one step, not two.
    if (a.cmd.verb === 'type' && out.at(-1)?.cmd.verb === 'click' && !out.at(-1).moved && out.at(-1).print?.css && out.at(-1).print.css === a.print?.css && a.print.role !== 'clickable') slow = out.pop().slow || slow;
    // Typed again into the same field: a correction, unless the page had taken the first text and emptied the field.
    if ((a.cmd.verb === 'type' || a.cmd.verb === 'select') && a.had !== '') { const i = out.findLastIndex((x) => x.cmd.verb === a.cmd.verb && x.print?.css && x.print.css === a.print?.css && x.url === a.url); if (i >= 0 && !out.slice(i + 1).some((x) => x.moved)) slow = out.splice(i, 1)[0].slow || slow; }
    out.push(slow ? { ...a, slow } : a);
    slow = false;
  }
  // Who opens an address by hand needs none of the steps before it, if they led to another website, to an error, or were only a look around.
  const looking = asks && out.every(looks);
  for (let i = out.length - 1; i > 0; i--) {
    if (out[i].cmd.verb !== 'open') continue;
    while (i > 0 && out[i - 1].moved && (looking || out[i - 1].status >= 400 || place(out[i - 1].led) !== place(out[i].led))) out.splice(--i, 1);
  }
  return out;
}

/** Values that no step shows must be the same as the first time. */
export const safe = (route, inputs) => (route.fixed || []).every((k) => flat(inputs[k]) === flat(route.inputs[k]));

/** Things that only have to be done if they get in the way. */
const AWAY = /^(accept|agree|allow|reject|decline|refuse|close|dismiss|got it|ok|okay|no,? thanks|not now|maybe later|later|skip|continue without|x|×|✕|akzeptieren|ablehnen|schlie|accepter|refuser|fermer|aceptar|rechazar|cerrar|accetta|rifiuta|chiudi|aceitar)/i;

const MATCH = `A web agent gets a new task. Below is a numbered list of tasks it already knows by heart; the parts that can change are in {braces}.
Is the new task the same as one of them, apart from the parts in braces? It must ask for exactly the same thing: nothing more, nothing less, nothing different. If in doubt, answer 0.
Answer as JSON: {"route": the number, or 0 if none, "inputs": [{"name": "item", "value": "copied exactly from the new task"}]}`;
const PAIRS = { type: 'array', items: { type: 'object', properties: { name: { type: 'string' }, value: { type: 'string' } }, required: ['name', 'value'], additionalProperties: false } };
const MATCH_SCHEMA = { type: 'object', properties: { route: { type: 'integer' }, inputs: PAIRS }, required: ['route', 'inputs'], additionalProperties: false };

const VARS = `You turn one finished web task into a reusable one.
inputs: which words of the task are values that someone could want to change next time: names, places, dates, numbers, search words? Copy each value exactly as it stands in the task and give it a short lower-case name. Leave out words that say what to do or where to do it. If nothing can vary, leave the list empty.
answer: true if the person wants to be told something, false if they only want something done.
short: if they want to be told something, only the information itself, copied exactly from the ANSWER in as few words as possible, without explanations: "£23.21" or "9 April 1918 in Copenhagen". Otherwise leave it empty.
Answer as JSON: {"inputs": [{"name": "city", "value": "Lisbon"}], "answer": false, "short": ""}`;
const VARS_SCHEMA = { type: 'object', properties: { inputs: PAIRS, answer: { type: 'boolean' }, short: { type: 'string' } }, required: ['inputs', 'answer', 'short'], additionalProperties: false };

/** The question that finds the changeable parts of a task, and the core of its answer. */
export const varsQuestion = (goal, answer = '') => ({ system: VARS, schema: VARS_SCHEMA, text: `TASK: ${goal}\nANSWER: ${cut(answer, 1500) || '(none)'}` });

export class Trails {
  constructor(dir = home()) { this.dir = join(dir, 'sites'); this.cache = new Map(); }

  file(where) { return join(this.dir, `${where.replace(/[^\w.-]/g, '_')}.json`); }
  async #read(where) { try { return JSON.parse(await readFile(this.file(where), 'utf8')); } catch { return null; } }

  /** What is known about a website. */
  async site(where) {
    if (!this.cache.has(where)) this.cache.set(where, { host: where, used: {}, routes: [], ...await this.#read(where) });
    return this.cache.get(where);
  }

  async save(site) {
    // Someone else may have learned something in the meantime.
    const disk = await this.#read(site.host);
    for (const r of disk?.routes || []) if (!site.routes.some((x) => flat(x.goal) === flat(r.goal)) && !this.gone?.has(flat(r.goal))) site.routes.push(r);
    for (const [k, n] of Object.entries(disk?.used || {})) site.used[k] = Math.max(site.used[k] || 0, n);
    await mkdir(this.dir, { recursive: true });
    const tmp = `${this.file(site.host)}.${process.pid}.tmp`;
    await writeFile(tmp, `${JSON.stringify(site, null, 1)}\n`, { mode: 0o600 });
    await rename(tmp, this.file(site.host));
  }

  forget(site, route) { site.routes = site.routes.filter((r) => r !== route); (this.gone ??= new Set()).add(flat(route.goal)); }

  /** Remembers which controls were useful here, whatever the task was. */
  used(site, acts) { for (const a of acts) if (a.node && a.node.k === 'control' && !a.choice) { const k = `${a.node.r}|${a.node.n || a.node.guess || ''}`; site.used[k] = (site.used[k] || 0) + 1; } }

  /**
   * Turns a finished run into a route.
   * @param {object} site
   * @param {{goal: string, start: string, acts: object[], end: {url: string, title: string, snap?: object}, answers: boolean, answer?: string, data?: any, tag?: string, old?: object, vars?: {name: string, value: string}[], cost?: number, calls?: number}} run
   */
  learn(site, { goal, start, acts, end, answers, answer = '', data, tag, old, vars = [], cost = 0, calls = 0 }) {
    const steps = essence(acts, answers);
    // A question that the first page answers is a route without steps.
    if (!steps.length && !answers) return null;
    // Only words that really stand in the task can be inputs. Longer ones first, so that "New York City" wins over "New York".
    const { text: said, inputs } = pattern(goal, vars.map((v) => [v.name.replace(/\W+/g, '_').toLowerCase().replace(/^(\d)/, '_$1'), v.value.trim()]));
    const all = Object.entries(inputs);
    const swap = (text, { row = false } = {}) => {
      let t = String(text ?? '');
      for (const [k, v] of all) {
        if (row && (v.length < 3 || /^\d+$/.test(v))) continue;
        // "June 14 2027" is also "June 14, 2027".
        t = t.replace(new RegExp(`(?<![\\p{L}\\p{N}{])${v.split(/[\s,]+/).map(esc).join('[\\s,]+')}(?![\\p{L}\\p{N}}])`, 'giu'), `{${k}}`);
        for (const [f, form] of Object.entries(DATE_FORMS)) if (!row && t && t === form(v)) t = `{${k}:${f}}`;
      }
      return t;
    };
    const swapUrl = (text) => {
      let t = String(text ?? '');
      for (const [k, v] of all) {
        // "facebook/react" stands in an address as it is, "green tea" does not.
        const forms = [[encodeURIComponent(v) === v ? 'url' : '', v], ...Object.entries(ALL_FORMS).map(([f, form]) => [f, form(v)]).filter(([, x]) => x && x !== v)];
        for (const [f, x] of forms) {
          const slot = f ? `{${k}:${f}}` : `{${k}}`;
          // "issue 4512" is the 4512 in the address, if there is only one.
          if (x.length > 2 && (!/^\d+$/.test(x) || t.match(whole(x))?.length === 1)) { t = t.replace(whole(x), () => slot); continue; }
          // A lone 2 in an address could mean anything, unless exactly one part of the query is 2.
          const lone = new RegExp(`(?<=[?&][^=&#]+=)${esc(x)}(?=&|#|$)`, 'g');
          if (t.match(lone)?.length === 1) t = t.replace(lone, () => slot);
        }
      }
      return t;
    };
    const about = keys(goal);
    const from = swapUrl(start);
    const seen = new Set(slots(from));
    const list = steps.map((a) => {
      const step = { verb: a.cmd.verb };
      if (a.cmd.value !== undefined) step.value = a.cmd.verb === 'open' ? swapUrl(a.cmd.value) : swap(a.cmd.value);
      if (a.cmd.enter) step.enter = true;
      if (a.state) step.state = a.state;
      if (a.slow) step.slow = true;
      if (a.print) step.print = { ...a.print, name: swap(a.print.name), row: swap(a.print.row, { row: true }), ...(a.print.text ? { text: swap(a.print.text) } : {}) };
      if (a.to) step.to = { ...a.to, name: swap(a.to.name), row: swap(a.to.row, { row: true }) };
      const name = a.print?.name || a.print?.text || '';
      if (a.top && AWAY.test(name.trim())) step.maybe = true;
      if (a.moved && a.status >= 400) step.err = true;
      const used = uniq([step.value, step.print?.name, step.print?.text, step.print?.row, step.to?.name, step.to?.row].flatMap(slots));
      used.forEach((k) => seen.add(k));
      const words = keys(`${step.print?.name || step.print?.text || ''} ${step.value ?? ''}`.replace(SLOT, ' '));
      // "14" is part of "June 14": with another date this step has to be thought about again.
      const part = all.filter(([k, v]) => !used.includes(k) && keys(v).some((w) => (w.length > 2 || /^\d+$/.test(w)) && words.includes(w))).map(([k]) => k);
      if (part.length) { step.part = part; part.forEach((k) => seen.add(k)); }
      const typed = /^(type|select)$/.test(a.cmd.verb) && !/\{\{/.test(a.cmd.value || '');
      if (!used.length && !step.maybe && ((a.choice && covered(a.choice, about) < 0.6) || (typed && covered(a.cmd.value, about) < 0.6))) step.choose = true;
      return step;
    });
    const at = answers && answer && end.snap ? remember(end.snap, answer, { goal, inputs, data, tag, old }) : null;
    const fixed = all.map(([k]) => k).filter((k) => !seen.has(k) && !shows(at, k));
    const route = { goal: said, inputs, ...(fixed.length ? { fixed } : {}), start: from, answers, ...(at ? { at } : {}), end: { path: swapUrl(pathOf(end.url)), title: swap(end.title) }, learned: new Date().toISOString().slice(0, 10), uses: 0, first: { calls, cost: Number(cost.toFixed(5)) }, steps: list };
    site.routes = [route, ...site.routes.filter((r) => flat(r.goal) !== flat(said))].slice(0, 200);
    return route;
  }

  /** A route whose pattern fits the task word for word. `safe` is false if a value differs that no step shows. */
  match(site, goal) {
    for (const route of site.routes) {
      for (const said of [route.goal, ...(route.also || [])]) {
        const inputs = fits(said, goal, route.inputs);
        if (inputs) return { route, inputs, safe: safe(route, inputs) };
      }
    }
    return null;
  }

  /** Routes that sound like this task, the most similar first. */
  near(site, goal) {
    const mine = keys(goal);
    const like = (r) => { const p = uniq(keys(r.goal.replace(SLOT, ' '))); return p.length ? p.filter((w) => mine.some((x) => close(w, x) > 0.8 || groups(w).some((g) => groups(x).includes(g)))).length / p.length : 0; };
    return site.routes.map((route) => ({ route, s: like(route) })).filter((x) => x.s >= 0.5).sort((a, b) => b.s - a.s).map((x) => x.route);
  }

  /** No pattern fits word for word. Perhaps the task is only phrased differently? One small question tells. */
  async recall(site, goal, ask) {
    const near = this.near(site, goal).slice(0, 8);
    if (!near.length) return null;
    const { json } = await ask({ system: MATCH, schema: MATCH_SCHEMA, text: `KNOWN TASKS:\n${near.map((r, i) => `${i + 1}. ${r.goal}`).join('\n')}\n\nNEW TASK: ${goal}` });
    const hit = near[json.route - 1];
    if (!hit) return { near: near[0] };
    const inputs = Object.fromEntries(json.inputs.map((x) => [x.name.replace(/[{}]/g, ''), x.value.trim()]));
    // The values must really stand in the task, and every one that is needed must be there.
    if (!slots(hit.goal).every((k) => inputs[k] && flat(goal).includes(flat(inputs[k])))) return { near: hit };
    this.alias(hit, goal, inputs);
    return { route: hit, inputs, safe: safe(hit, inputs) };
  }

  /** The same task in other words. Next time these words are enough to find the way. */
  alias(route, goal, inputs) {
    const names = slots(route.goal);
    const { text } = pattern(goal, names.map((k) => [k, inputs[k]]));
    if (names.every((k) => slots(text).includes(k)) && !fits(route.goal, goal, inputs) && !(route.also || []).some((p) => flat(p) === flat(text))) route.also = [text, ...(route.also || [])].slice(0, 6);
  }
}
