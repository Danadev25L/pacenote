/**
 * The pace notes: what the AI gets to see of a page.
 *
 * A small page is shown whole. Of a big page only the part that fits a token budget is
 * shown: the controls most likely to be needed next, each with the heading and the row it
 * belongs to, plus a short list of what was left out.
 */
import { outline, textBelow } from './outline.js';
import { chances, facts, sign } from './rank.js';
import { keys, tokens } from './words.js';
import { MODEL } from './model.js';
import { cut } from './text.js';

/** How many tokens the notes of one page may cost. */
export const BUDGET = 1000;

const WORD = { textbox: 'field', searchbox: 'search field', password: 'password field', spinbutton: 'number field', combobox: 'select', listbox: 'select', menuitem: '', menuitemcheckbox: 'checkbox', menuitemradio: 'radio',
  link: '', clickable: '', treeitem: '', gridcell: '', button: 'button', option: 'option', file: 'file field', date: 'date field', time: 'time field', datetime: 'date-time field', month: 'month field', week: 'week field', color: 'color field' };
const PART = { navigation: 'nav', banner: 'top bar', contentinfo: 'footer', complementary: 'side', form: 'form', search: 'search', dialog: 'DIALOG', alertdialog: 'DIALOG', popup: 'POPUP', main: 'main', region: 'part', frame: 'frame' };
const QUIET = new Set(['not checked', 'focused', 'off', 'current']);

/** One control in as few words as possible: `[12] button Buy (disabled)`. */
export function line(n, { max = 70, goal = null } = {}) {
  if (n.k === 'text') return n.t;
  if (n.k === 'heading') return `# ${n.n}`;
  const word = WORD[n.r] ?? n.r;
  const name = n.n && !(n.guess && n.n.length < 4) ? cut(n.n, max) : n.guess ? `(${n.guess}?)` : n.ph ? '' : n.u ? `(${cut(n.u, 40)})` : '(no name)';
  let s = `[${n.i}]${word ? ` ${word}` : ''}${name ? ` ${name}` : ''}`;
  if (n.ph && n.ph !== n.n) s += ` "${cut(n.ph, 40)}"`;
  if (n.v && n.v !== n.n) s += ` = ${cut(n.v, 60)}`;
  if (n.o) {
    const others = n.o.filter((x) => x && x !== n.v);
    const few = others.length <= 8 ? others : [...others.filter((x) => goal && keys(x).some((w) => goal.has(w))).slice(0, 5), ...others.slice(0, 3)];
    if (few.length) s += ` {${[...new Set(few)].map((x) => cut(x, 28)).join('|')}${others.length > few.length ? `|… ${others.length} options` : ''}}`;
  }
  const state = (n.s || []).filter((x) => !QUIET.has(x));
  if (n.hov) state.push('shows on hover');
  if (state.length) s += ` (${state.join(', ')})`;
  if (n.d) s += ` – ${cut(n.d, 60)}`;
  return s;
}

/**
 * Rows: list items and table rows with more than one thing in them. A menu of single links has none.
 * Returns for every node the row it stands in, or -1.
 */
function rowsOf(o) {
  const { nodes, info, kids } = o;
  const size = new Map();
  const leaves = (at) => { let c = 0; for (const k of kids[at]) c += nodes[k].k === 'box' ? leaves(k) : 1; size.set(at, c); return c; };
  o.roots.forEach((r) => { if (nodes[r].k === 'box') leaves(r); });
  const row = nodes.map(() => -1);
  nodes.forEach((n, at) => { const i = info[at].item; if (i < 0) return; row[at] = (size.get(i) ?? 0) > 1 ? i : row[i]; });
  return row;
}

/**
 * Writes down the chosen nodes in reading order, with just enough around them to make sense.
 * @param {ReturnType<typeof outline>} o
 * @param {Set<number>} keep
 */
export function write(o, keep, { whole = false, goal = null } = {}) {
  const { nodes, info } = o;
  const row = (o.row ??= rowsOf(o));
  const out = [];
  let cur = '';
  let part = null;
  let section = -1;
  let inRow = -1;
  const end = () => { if (cur && !/: $|^- $/.test(cur)) out.push(cur); cur = ''; };
  const add = (s) => { cur += (!cur || /(: |^- )$/.test(cur) ? '' : ' · ') + s; };

  // How many rows of each list are left out?
  const lists = new Map();
  if (!whole) {
    nodes.forEach((n, at) => { if (n.k === 'box' && n.r === 'item' && row[at] !== at && o.kids[at].some((k) => row[k] === at)) { const l = info[at].list; const g = lists.get(l) || { all: 0, seen: new Set() }; g.all++; lists.set(l, g); } });
    for (const at of keep) if (row[at] >= 0) lists.get(info[row[at]].list)?.seen.add(row[at]);
  }
  let list = -1;
  const closeList = () => { const g = lists.get(list); if (g && g.seen.size && g.all - g.seen.size >= 3) { end(); out.push(`… +${g.all - g.seen.size} rows`); } list = -1; };

  for (const at of [...keep].sort((a, b) => a - b)) {
    const n = nodes[at];
    if (n.k === 'box') continue;
    const me = info[at];
    const r = row[at];
    const l = r >= 0 ? info[r].list : -1;
    if (l !== list) { closeList(); list = l; if (r < 0) end(); }
    if (me.region !== part) {
      end();
      part = me.region;
      inRow = -1;
      const b = nodes[part];
      if (b && (b.n || !/^(main|region)$/.test(b.r))) add(`${PART[b.r] || b.r}${b.n ? ` ${cut(b.n, 40)}` : ''}: `);
    }
    if (n.k === 'heading') { end(); out.push(line(n)); section = at; inRow = -1; continue; }
    if (me.section !== section && me.section >= 0 && !keep.has(me.section)) { const label = cur; end(); if (/: $/.test(label)) out.push(label.trim()); out.push(`# ${cut(nodes[me.section].n, 60)}`); inRow = -1; }
    section = me.section;
    if (r !== inRow) { if (r >= 0 || inRow >= 0) { if (!cur.endsWith(': ')) end(); if (r >= 0 && !cur) cur = '- '; } inRow = r; }
    if (n.k === 'text') { if (whole && n.t.length > 100 && r < 0) end(); add(whole ? n.t : cut(n.t, 160)); } else {
      // Fields get a line of their own, so that name, value and options are easy to tell apart.
      const field = r < 0 && /field|select/.test(WORD[n.r] || '');
      if (field) end();
      add(line(n, { goal, max: whole ? 160 : 70 }));
      if (field) end();
    }
  }
  closeList();
  end();
  return out.join('\n');
}

/** The part of a row that tells which row it is: its title, and a price or date if there is one. */
export function rowLabel(o, item, not) {
  const picks = [];
  const go = (i) => { for (const k of o.kids[i]) { const n = o.nodes[k]; if (n.k !== 'box' && k !== not) picks.push(k); if (n.k !== 'control' && picks.length < 14) go(k); } };
  go(item);
  // A button is no title, unless picture and name of the row are two buttons that say the same.
  const twice = (n) => picks.filter((k) => o.nodes[k].r === n.r && o.nodes[k].n === n.n).length > 1;
  const good = picks.filter((k) => { const n = o.nodes[k]; const t = n.k === 'text' ? n.t : n.n; return t && t.length > 2 && !/^image/.test(t) && (n.r !== 'button' || twice(n)); });
  const first = good.find((k) => o.nodes[k].k === 'heading') ?? good.find((k) => (o.nodes[k].k === 'text' ? o.nodes[k].t : o.nodes[k].n).length > 6) ?? good[0];
  const fact = good.find((k) => k !== first && o.nodes[k].k === 'text' && /[$€£¥]\s?\d|\d[\d.,]*\s?(€|usd|eur|kr)\b/i.test(o.nodes[k].t));
  return [first, fact].filter((k) => k !== undefined);
}

/**
 * The notes for one page.
 * @param {object} snap what the page reader returned
 * @param {{goal?: string, look?: string, history?: object[], before?: Set<string>, known?: Record<string, number>, budget?: number, model?: object}} [ask]
 * `shown` holds the numbers of everything in the notes, `seen` counts the controls among it, `controls` all of the page.
 */
export function notes(snap, ask = {}) {
  const budget = ask.budget ?? BUDGET;
  const o = outline(snap);
  const { nodes, info } = o;
  const goal = new Set(keys(`${ask.goal || ''} ${ask.look || ''}`));
  const usable = nodes.map((n, at) => at).filter((at) => nodes[at].k !== 'box');
  const all = usable.filter((at) => nodes[at].k === 'control').length;

  const full = write(o, new Set(usable), { whole: true, goal });
  const cost = tokens(full);
  if (cost <= budget * 1.2) return { text: full, whole: true, shown: usable.map((at) => nodes[at].i).filter(Boolean), tokens: cost, controls: all, seen: all, outline: o, left: '' };

  const { rows } = facts(snap, ask, o);
  const model = ask.model || MODEL;
  const p = chances(rows, model);

  const keep = new Set();
  let spent = 40;
  const seenSection = new Set();
  const take = (at, extra = 0) => {
    if (keep.has(at)) return 0;
    const n = nodes[at];
    const me = info[at];
    let c = tokens(n.k === 'text' ? cut(n.t, 160) : line(n, { goal })) + 1 + extra;
    const also = [];
    if (me.section >= 0 && !seenSection.has(me.section)) c += Math.min(22, tokens(nodes[me.section].n)) + 3;
    if (me.item >= 0 && n.k === 'control') for (const k of rowLabel(o, me.item, at)) if (!keep.has(k)) { also.push(k); c += Math.min(60, tokens(nodes[k].k === 'text' ? cut(nodes[k].t, 160) : line(nodes[k]))) + 1; }
    return { c, also };
  };
  const add = (at) => {
    const t = take(at);
    if (!t) return true;
    if (spent + t.c > budget) return false;
    spent += t.c;
    keep.add(at);
    t.also.forEach((k) => keep.add(k));
    if (info[at].section >= 0) seenSection.add(info[at].section);
    return true;
  };

  // Things the AI must never miss: messages, and an open dialog's title.
  nodes.forEach((n, at) => { if (n.k === 'text' && n.p >= 0) { const b = nodes[n.p]; if (b.k === 'box' && (b.r === 'alert' || b.r === 'status') && n.t.length < 200) add(at); } if (n.k === 'heading' && info[at].top) add(at); });
  // Most chance per token first.
  const price = rows.map(({ at }) => 10 + Math.min(60, tokens(nodes[at].k === 'text' ? cut(nodes[at].t, 160) : line(nodes[at], { goal }))));
  const best = (chance) => rows.map((r, j) => ({ at: r.at, v: chance[j] / price[j] })).sort((a, b) => b.v - a.v);
  // What people need is rarely far down the page, and the model has learned that. But a task may name row 41
  // of a long list, so a tenth of the space goes to the best matches wherever they are.
  const tenth = spent + budget * 0.1;
  for (const { at } of best(chances(rows, { ...model, w: { ...model.w, farDown: 0 } }))) if (spent >= tenth || !add(at)) break;
  let misses = 0;
  for (const { at } of best(p)) if (!add(at) && ++misses > 12) break;

  const text = write(o, keep, { goal });
  return { text, whole: false, shown: [...keep].map((at) => nodes[at].i).filter(Boolean), tokens: tokens(text), controls: all, seen: [...keep].filter((at) => nodes[at].k === 'control').length, outline: o, left: leftOut(o, keep), chance: new Map(rows.map((r, j) => [nodes[r.at].i, p[j]])) };
}

/** Names the parts of the page of which nothing is shown, so the AI knows what to ask for. */
function leftOut(o, keep) {
  const { nodes, info } = o;
  const parts = new Map();
  nodes.forEach((n, at) => {
    if (n.k !== 'control') return;
    const me = info[at];
    const r = me.region >= 0 ? nodes[me.region] : null;
    const name = r && r.r !== 'main' ? `${PART[r.r] || r.r}${r.n ? ` ${cut(r.n, 24)}` : ''}` : me.section >= 0 ? `# ${cut(nodes[me.section].n, 28)}` : 'top';
    const g = parts.get(name) || { all: 0, seen: 0 };
    g.all++;
    if (keep.has(at)) g.seen++;
    parts.set(name, g);
  });
  return [...parts].filter(([, g]) => g.all - g.seen >= 3).sort((a, b) => b[1].all - b[1].seen - a[1].all + a[1].seen).slice(0, 8).map(([k, g]) => `${k} (${g.all - g.seen})`).join(', ');
}

/** What changed since the last look, for after an action. */
export function changes(before, snap, { max = 12 } = {}) {
  if (!before?.size) return [];
  return snap.nodes.filter((n) => n.i && !before.has(sign(n))).slice(0, max);
}

export { outline, textBelow, cut };
