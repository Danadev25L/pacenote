/**
 * Where the answer stood. A question that an AI answered once can be answered again without one:
 * the page is opened as always, and the answer is read at the same place, next to the same label,
 * under the same heading.
 *
 * Reading the wrong thing would be worse than asking the AI again, so:
 * - All places where the answer stood are remembered, and all that are there today must agree.
 * - A place only counts if a label explains it, or if everything around it looks as it did.
 * - The place must have to do with the question. If it does not, the AI is asked once more,
 *   and only when both say the same new thing is the place trusted.
 * - Questions about "the cheapest" or "the next one" are new questions every day.
 * - Lists of values are never remembered: tomorrow there may be one more.
 */
import { MOST, number } from './compare.js';
import { isInside, lines, outline } from './outline.js';
import { cut } from './text.js';
import { close, groups, keys, words } from './words.js';

/** 1,234.5 and 1 234.5 and 19:47 are one number each. */
const NUMBER = '(?:(?<!\\d)\\d{1,3}(?: \\d{3})+(?:[.,]\\d+)?(?!\\d)|\\d+(?:[.,:]\\d+)*)';
const NUMBERS = new RegExp(NUMBER, 'g');
const MONTH = '(?:jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\\.?';
const CLOCK = '(?:,? (?:at )?\\d\\d?:\\d\\d(?::\\d\\d)?(?: ?(?:UTC|GMT|Z|am|pm|a\\.m\\.|p\\.m\\.))?)?';
const DATE = `(?:\\d{4}-\\d\\d-\\d\\d(?:T\\d\\d:\\d\\d(?::\\d\\d(?:\\.\\d+)?)?(?:Z|[+-]\\d\\d:?\\d\\d)?)?${CLOCK}|\\d{1,2}(?:st|nd|rd|th)? ${MONTH},? \\d{4}${CLOCK}|${MONTH} \\d{1,2}(?:st|nd|rd|th)?,? \\d{4}${CLOCK}|(?<!\\d(?:st|nd|rd|th)? )${MONTH} \\d{4})`;
const IS_DATE = new RegExp(`^${DATE}$`, 'i');
const VERSION = 'v?\\d+(?:\\.\\d+)+(?:[-+.~_]?[a-z\\d]+)*';
const IS_VERSION = new RegExp(`^${VERSION}$`, 'i');
/** Any word for a day. Beside an answer it says nothing: "3 days ago" is "last week" soon. */
const DAY = `(?:${DATE}|(?:\\d+|an?|one|two|few) (?:second|minute|hour|day|week|month|year)s? ago|last (?:week|month|year)|yesterday|today|just now|(?:mon|tues|wednes|thurs|fri|satur|sun)day)`;
/** Fingerprints, such as 4f2e9a1. */
const HASHES = /(?<![\p{L}\p{N}])(?=[a-f]*\d)(?=\d*[a-f])[\da-f]{7,}(?![\p{L}\p{N}])/giu;
const DAYS = new RegExp(`(?<![\\p{L}\\p{N}])${DAY}(?![\\p{L}\\p{N}])`, 'giu');

const flat = (s) => String(s ?? '').replace(/[\s\u00a0]+/g, ' ').trim();
const low = (s) => flat(s).toLowerCase();
const esc = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
const whole = (s) => `(?<![\\p{L}\\p{N}])${esc(s)}(?![\\p{L}\\p{N}])`;

/** Not an answer, only the lack of one. */
const NOTHING = /^(n\/?a|none|null|undefined|nan|unknown|unavailable|not (yet )?(available|known|set|specified)|unspecified|no data|loading|please wait|tba|tbd|coming soon|see |-+$)/i;
/** Which one is meant depends on the day. */
const MOVES = /\b(\w{3,}est|first|second|third|last|previous|top|new|next|upcoming|recent(ly)?|tomorrow|yesterday)\b/gi;
const NOW = /\b(current(ly)?|now|today'?s?|tonight|this (?:week|month|year|morning|evening|weekend))\b/gi;
const WINDOW = /\b(last|past|previous|next) (?:\d+|few|couple of) \w+/gi;
/** Words of an answer that say nothing by themselves. "Not", "about" and "until" are not among them. */
const PLAIN = /^(a|an|the|of|in|on|at|to|by|for|from|and|or|with|as|is|are|was|were|be|been|has|have|had|it|its|he|she|they|his|her|their|this|that|there|you|your|which|who|&|\+|[-–—/|·•:;,.]+)$/i;
const JOINS = /^[\s,;/|&+•·]*(?:and|or)?[\s,;/|&+•·]*$/i;
/** What an answer looks like can be enough: a price answers "how much", a date answers "when". */
const KINDS = [
  [/[$€£¥₹]|\b(eur|usd|gbp)\b/i, /\b(cost|price|pay|fee|fare|how much|cheap|expensive|worth|total|balance|amount|kostet|preis|precio|prix)\w*/i],
  [new RegExp(DATE, 'i'), /\b(when|date|day|born|died|released?|published)\b/i],
  [/^\D{0,2}\d+(\.\d+){1,3}\b/, /\b(version|release)\b/i],
  [/^\d{1,2}[:.]\d\d\b/, /\b(when|time|hours?|open|close)\b/i],
];

/** What tells a place from the others. `ANY` stands for whatever there is. */
const [OWN, HEAD, ROW, PREV, NEXT, NTH, MORE, GROUP, LOOK, UNDER] = Array(10).keys();
const ANY = '*';

/** The question, the inputs of the task, and the numbers that belong to the question ("room 101"). */
function context(o, goal, inputs = {}) {
  const list = Object.entries(inputs).filter(([, v]) => v && v.length > 1).sort((a, b) => b[1].length - a[1].length).map(([k, v]) => [k, new RegExp(whole(flat(v)), 'giu')]);
  const c = { o, list, inputs, keep: new Set(String(goal).match(NUMBERS) || []), L: lines(o), seen: new Map(), rows: new Map(), rowOf: new Map(), labels: new Map(), heads: new Map(), under: new Map() };
  c.goal = noSlots(slot(goal, c)).replace(/\s+/g, ' ');
  c.version = /\b(version|release)\b/i.test(c.goal);
  // A word that stands in every other line explains none of them.
  c.low = c.L.map((l) => l.text.toLowerCase());
  c.ask = [...new Set(keys(c.goal))].filter((w) => c.low.reduce((k, t) => k + t.includes(w), 0) <= Math.max(12, 0.03 * c.low.length));
  return c;
}

const slot = (text, c) => c.list.reduce((t, [k, re]) => t.replace(re, () => `{${k}}`), text);
const noSlots = (t) => t.replace(/\{[\w#@%]+\}/g, ' ');
/** The words around an answer as they stand there on any day and for any input: "Built by {name} on {@}". */
const frame = (text, c) => {
  let parts = slot(text, c).split(/(\{\w+\})/);
  for (const [what, sign] of [[DAYS, '{@}'], [HASHES, '{%}'], [NUMBERS, '{#}']]) parts = parts.flatMap((p, i) => (i % 2 ? [p] : p.replace(what, (d) => ((sign === '{#}' ? c.keep.has(d) : c.goal.includes(d)) ? d : `\u0000${sign}\u0000`)).split('\u0000')));
  return parts.join('');
};
/** The same as a pattern. */
const pattern = (text, c) => text.split(/(\{[\w#@%]+\})/).map((p, i) => (i % 2 ? ({ '{#}': NUMBER, '{@}': DAY, '{%}': '[\\da-f]{7,}' }[p] ?? esc(flat(c.inputs[p.slice(1, -1)] ?? p))) : esc(p).replace(/ /g, '\\s+'))).join('');

/** A neighbour as it looks on any day. What holds an input is only {its name}. */
function mark(text, c) {
  const t = frame(flat(text), c);
  const has = c.list.map(([k]) => `{${k}}`).filter((k) => t.includes(k));
  return has.length ? has.sort().join('') : cut(t.toLowerCase(), 80);
}

/** "£23.21" is £# and "3 kg" is # a: today the same must stand there. Names and longer texts may be anything. */
function shape(s, c) {
  const t = flat(s);
  if (!/\d/.test(t)) return 'text';
  if (IS_DATE.test(t)) return 'date';
  if (c.version && IS_VERSION.test(t)) return 'version';
  const l = t.replace(NUMBERS, '#').split(' ');
  const letters = (t.match(/\p{L}/gu) || []).length;
  if (l.length > 3 || (/^\p{L}{3}/u.test(t) && letters > (t.match(/\d/g) || []).length)) return 'text';
  return l.map((w) => { const x = w.replace(/\p{L}+/gu, 'a'); return (x.match(/a#|#a/g) || []).length > 1 ? 'code' : x; }).join(' ');
}

/** What to look for between the words around the answer. */
function looksLike(sh) {
  if (sh === 'text') return '.+?';
  const inner = sh === 'date' ? DATE : sh === 'version' ? VERSION : sh === 'code' ? '\\S+' : sh.split(/([#a ])/).map((x) => ({ '#': NUMBER, a: '\\p{L}+', ' ': '\\s+' }[x] ?? esc(x))).join('');
  return `(?<![\\p{L}\\p{N}]|\\d[.,:])${inner}(?![\\p{L}\\p{N}]|[.,:]\\d)`;
}

/** Everything around a line: its column, its row, its neighbours, its heading. */
function signature(u, c) {
  if (!c.seen.has(u)) c.seen.set(u, sign(u, c));
  return c.seen.get(u);
}

/** What a line says about its neighbours. A field is known by its name, not by its value. */
function labelOf(u, c) {
  if (!c.labels.has(u)) { const x = c.o.nodes[c.L[u].at]; c.labels.set(u, mark((x.k === 'control' && x.v ? x.n : c.L[u].text) || x.guess, c)); }
  return c.labels.get(u);
}

/** The lines inside a box, and which of them look alike. */
function rowOf(u, item, c) {
  if (!c.rowOf.has(item)) {
    const list = [u];
    for (const dir of [-1, 1]) for (let k = u + dir; c.L[k] && isInside(c.o.nodes, c.L[k].at, item); k += dir) if (dir < 0) list.unshift(k); else list.push(k);
    c.rowOf.set(item, sorted(list, c));
  }
  return c.rowOf.get(item);
}
function sorted(list, c) {
  const row = list.filter((k) => labelOf(k, c));
  const alike = new Map();
  for (const k of row) { const sh = shape(c.L[k].text, c); if (sh !== 'text') alike.set(sh, [...(alike.get(sh) || []), k]); }
  return { row, alike };
}

function sign(u, c) {
  const { L, o: { nodes, info } } = c;
  const n = nodes[L[u].at];
  const size = (list) => { if (!c.rows.has(list)) c.rows.set(list, nodes.filter((x, k) => x.r === 'item' && info[k].list === list).length); return c.rows.get(list); };
  // Its row. A row that holds nothing else belongs to the row around it.
  let found = { row: [], alike: new Map() };
  let rows = 0;
  let { item } = info[L[u].at];
  for (; item >= 0; item = info[item].item) {
    found = rowOf(u, item, c);
    if (info[item].list >= 0) rows = Math.max(rows, size(info[item].list));
    if (found.row.length > 1) break;
  }
  if (item < 0) {
    // Not in a row: what stands close to it.
    const close = [u];
    for (const dir of [-1, 1]) for (let k = u + dir, near = 0; L[k] && nodes[L[k].at].k !== 'heading' && near < 3; k += dir) if (labelOf(k, c)) { near++; if (dir < 0) close.unshift(k); else close.push(k); }
    found = sorted(close, c);
  }
  const { row, alike } = found;
  const before = row.findLast((k) => k < u);
  const next = row.find((k) => k > u);
  const like = alike.get(shape(L[u].text, c)) || [];
  const after = next === undefined ? null : nodes[L[next].at];
  // The first line names the row, unless a heading does, or the row is half the page.
  const { section } = info[L[u].at];
  const first = item >= 0 && rows >= 3 && row.length <= 12 && row[0] < u && !(section >= 0 && isInside(nodes, section, item)) ? row[0] : -1;
  // In a table: the title of the column, and the title above a group of rows.
  let head = '';
  let group = '';
  const { list } = info[L[u].at];
  if (n.c !== undefined && list >= 0) {
    let table = list;
    while (nodes[table].p >= 0 && nodes[nodes[table].p].r === 'table') table = nodes[table].p;
    if (!c.heads.has(table)) { const m = new Map(); nodes.forEach((x, i) => { if (x.th && !m.has(x.c) && isInside(nodes, i, table)) m.set(x.c, i); }); c.heads.set(table, m); }
    const k = c.heads.get(table).get(n.c);
    if (k !== undefined && k !== L[u].at) head = mark(nodes[k].t ?? nodes[k].n, c);
    if (n.c > 0 && item >= 0) for (let g = row[0] - 1, left = 60; L[g] && left-- && isInside(nodes, L[g].at, table); g--) {
      const it = info[L[g].at].item;
      const alone = (x) => !L[x] || !isInside(nodes, L[x].at, it);
      if (it >= 0 && nodes[L[g].at].c === 0 && alone(g - 1) && alone(g + 1)) { group = labelOf(g, c); break; }
    }
  }
  const near = [];
  near[OWN] = n.k === 'control' && n.v ? mark(n.n, c) : '';
  near[HEAD] = head;
  near[ROW] = first >= 0 ? labelOf(first, c) : '';
  near[PREV] = before === undefined ? '' : labelOf(before, c);
  near[NEXT] = after ? labelOf(next, c) : '';
  near[NTH] = like.length > 1 ? `${like.indexOf(u) + 1}/${like.length}` : '';
  near[MORE] = after && after.k === n.k && after.r === n.r && after.x === n.x && after.p === n.p ? '+' : '';
  near[GROUP] = group;
  near[LOOK] = n.k === 'text' && n.x ? mark(n.x.replace(/\d+/g, '0'), c) : '';
  near[UNDER] = underOf(section, c);
  return { near, rows };
}
/** The heading above. */
function underOf(section, c) {
  if (!c.under.has(section)) c.under.set(section, section < 0 ? '' : mark(c.o.nodes[section].n, c));
  return c.under.get(section);
}

const same = (a, b) => a === b || close(a, b) > 0.8 || groups(a).some((g) => groups(b).includes(g));
/** Does a label use a word of the question? */
const asked = (label, c) => Boolean(label) && label !== ANY && keys(noSlots(label)).some((w) => c.ask.some((q) => same(w, q)));
const around = (p) => [p.before, p.after, ...p.near.filter((_, i) => i !== LOOK)].join(' ');

/** How much does this place have to do with the question? "Release date" a lot, if somebody asks when it was released. */
function fitsQuestion(p, fact, c) {
  const near = keys(noSlots(`${around(p)} ${fact}`)).filter((w) => !/^\d+$/.test(w));
  const look = keys(noSlots(p.near[LOOK]), true);
  const hits = c.ask.reduce((n, q) => n + (near.includes(q) ? 2 : near.some((w) => same(w, q)) || look.includes(q) ? 1 : 0), 0);
  return hits + (KINDS.some(([looks, about]) => looks.test(fact) && about.test(c.goal)) ? 1 : 0);
}

/** All places on the page where a fact stands and can be found again. */
function placesOf(fact, c) {
  const want = flat(fact);
  const re = new RegExp(whole(want), 'iu');
  const goal = c.goal.replace(WINDOW, ' ');
  const moving = [...goal.matchAll(MOVES)].map((m) => m[0].toLowerCase());
  const now = [...goal.matchAll(NOW)].map((m) => m[0].toLowerCase());
  const found = new Map();
  c.L.forEach((l, u) => {
    const m = re.exec(l.text);
    if (!m) return;
    const [left, right] = [l.text.slice(0, m.index), l.text.slice(m.index + m[0].length)];
    const { near, rows } = signature(u, c);
    if (rows >= 3 && moving.length + now.length) {
      // "The first bank holiday": which row that is changes with time. Only a row that says so itself can be trusted.
      const text = `${near.join(' ')} ${left} ${right}`.toLowerCase();
      const says = (w) => text.includes(w);
      if (moving.length ? !moving.some(says) : !now.some(says) && ![near[ROW], near[PREV], near[OWN], left].some((t) => asked(t, c))) return;
    }
    const p = { before: frame(left.slice(-60), c), after: frame(right.slice(0, 60), c), ...(left.length > 60 ? { cutLeft: true } : {}), ...(right.length > 60 ? { cutRight: true } : {}), shape: shape(want, c), near };
    found.set(JSON.stringify(p), p);
  });
  const l = [...found.values()].map((p) => { const fit = fitsQuestion(p, want, c); return { p, fit, s: 200 * fit - p.before.length - p.after.length }; }).sort((a, b) => b.s - a.s);
  // Where one place is explained by the question, those that are not are there by chance. The same if there are very many.
  const good = l.filter((x) => x.fit > 0 || (l[0].fit < 1 && l.length <= 12)).slice(0, 12).map(({ p }) => ways(p, c).find((w) => leads(w, want, c))).filter(Boolean).map((p) => (p.near[PREV] && p.near[PREV] !== ANY && leads({ ...p, only: true }, want, c) ? { ...p, only: true } : p));
  return [...new Map(good.map((p) => [JSON.stringify(p), p])).values()].slice(0, 4);
}

/**
 * What is needed to find a place again? Words that explain the answer are enough: "Released: May 14" is the same
 * place whatever stands beside it. Without such words everything around has to look the same.
 * The first of these ways that finds only this one place is taken.
 */
function ways(p, c) {
  const out = [];
  const strict = p.shape !== 'text';
  const says = (t) => /\p{L}{2}|\{\w+\}/u.test(t);
  // A heading that has nothing to do with the question may be another one tomorrow.
  const free = p.near[UNDER] && !/\{\w+\}/.test(p.near[UNDER]) && !asked(p.near[UNDER], c);
  const explained = (way) => { if (free) out.push({ ...way, near: way.near.map((x, i) => (i === UNDER ? ANY : x)) }); out.push(way); };
  /** Only these neighbours count. What follows a text always does, if it is more of the same. */
  const only = (...keep) => p.near.map((x, i) => (keep.includes(i) || i === OWN || i === HEAD || i === ROW || i === UNDER || (i === MORE && !strict) || (i === GROUP && asked(x, c)) ? x : ANY));
  const short = (before, after) => ({ ...p, before, after, ...(p.cutLeft || before.length < p.before.length ? { cutLeft: true } : {}), ...(p.cutRight || after.length < p.after.length ? { cutRight: true } : {}) });
  if (strict) {
    // "Released: May 14, 2026"
    const label = /(?:^|[.;,|•·] ?|\s)((?:[^\s.;:|•·]+ ){0,3}[^\s.;:|•·]*\p{L}[^\s.;:|•·]*: ?)$/u.exec(p.before)?.[1];
    if (label) (asked(label, c) ? explained : (w) => out.push(w))({ ...short(label, ''), near: only() });
    // "... its area is 1,285 km2": from the word that explains it up to the answer.
    const bits = pieces(p.before);
    const at = bits.findLastIndex((w) => asked(w, c));
    if (at >= 0 && bits.length - at < 12) explained({ ...short(bits.slice(at).join(''), ''), near: only() });
    const then = pieces(p.after);
    const to = then.findIndex((w) => asked(w, c));
    if (to >= 0 && to < 8) explained({ ...short('', then.slice(0, to + 1).join('')), near: only() });
    // The only date in the row "Born".
    if ([OWN, HEAD, ROW].some((i) => asked(p.near[i], c))) explained({ ...short('', ''), near: only() });
    if (asked(p.near[PREV], c)) explained({ ...short('', ''), near: only(PREV, NTH) });
  } else if (!p.before && [OWN, HEAD, ROW, PREV].some((i) => asked(p.near[i], c))) {
    // "Peruvian sol (PEN)", "Lima 12°S 77°W": the name ends where a number or a bracket begins.
    const end = /^ ?(?:[([|–—]|\{[#@]\})/.exec(p.after)?.[0];
    if (end) explained({ ...short('', end), near: only(PREV) });
  }
  if (says(p.before + p.after)) out.push({ ...p, near: only() });
  // The label right before it.
  if (says(p.near[PREV]) && !p.near[PREV].includes('{') && (/:$/.test(p.near[PREV]) || asked(p.near[PREV], c))) (asked(p.near[PREV], c) ? explained : (w) => out.push(w))({ ...p, near: only(PREV, ...(/[$€£¥₹]/.test(p.shape) ? [NTH] : [])) });
  // No label, but the page's own name for it ("release-date").
  if (p.near[LOOK] && says(p.near[UNDER])) out.push({ ...p, near: only(LOOK, NTH) });
  return [...out, { ...p, near: p.near.map((x, i) => (i === GROUP && !asked(x, c) ? ANY : x)) }];
}

/** A place must lead back to the fact, here and now. Otherwise it is no use tomorrow. */
const leads = (p, want, c) => { const r = readAt(p, c); return r.sure && low(r.text) === low(want); };

const pieces = (t) => t.match(/\{[\w#@%]+\}|[\p{L}\p{N}]+|\s+|[^\p{L}\p{N}\s]/gu) || [];
/** What two texts have in common at their end, or at their beginning. */
function common(a, b, end) {
  const [x, y] = [pieces(a), pieces(b)];
  if (end) { x.reverse(); y.reverse(); }
  let k = 0;
  while (k < x.length && k < y.length && x[k] === y[k]) k++;
  const text = (end ? x.slice(0, k).reverse() : x.slice(0, k)).join('');
  return { text: text.trim() ? text : '', all: k === x.length && k === y.length };
}

/**
 * The same place on two pages, with other things around it: what differs says nothing.
 * "requests 2.34.2" stands above "Python HTTP for Humans", "flask 3.1.2" above something else.
 */
function general(a, b) {
  if (a.shape !== b.shape) return null;
  const differ = a.near.flatMap((t, i) => (t === b.near[i] || t === ANY || b.near[i] === ANY ? [] : [i]));
  // Two neighbours may differ if the page itself has a name for this place.
  if (differ.includes(MORE) || differ.includes(LOOK) || differ.length > (a.near[LOOK] && a.near[LOOK] !== ANY ? 2 : 1)) return null;
  const near = a.near.map((t, i) => (t === b.near[i] ? t : ANY));
  const left = common(a.before, b.before, true);
  const right = common(a.after, b.after, false);
  const cutLeft = !left.all || a.cutLeft || b.cutLeft;
  const cutRight = !right.all || a.cutRight || b.cutRight;
  // A text has to begin and end somewhere.
  if (a.shape === 'text' && ((cutLeft && !left.text.trim()) || (cutRight && !right.text.trim()))) return null;
  if (!/\p{L}{2}|\{\w+\}/u.test([...near, left.text, right.text].join(' '))) return null;
  return { before: left.text, after: right.text, ...(cutLeft ? { cutLeft: true } : {}), ...(cutRight ? { cutRight: true } : {}), shape: a.shape, near, ...(a.only && b.only && near[PREV] !== ANY ? { only: true } : {}) };
}

/** Reads what stands at one place today. `there` is false if nothing looks like it. */
function readAt(p, c) {
  const what = looksLike(p.shape);
  const test = new RegExp(`${p.cutLeft ? '' : '^'}${pattern(p.before, c)}(${what})${pattern(p.after, c)}${p.cutRight ? '' : '$'}`, 'giu');
  // "Price: £60 £45": which of the two is it?
  const twice = p.shape !== 'text' && p.cutRight && !p.after ? new RegExp(`^[^\\p{L}\\p{N}]{1,6}?(${what})`, 'iu') : null;
  // A quick look first: the longest word that has to stand there.
  const must = pieces(noSlots(`${p.before} ${p.after}`)).reduce((a, w) => (w.length > a.length ? w : a), '').toLowerCase().trim();
  const hits = [];
  let there = false;
  c.L.forEach((l, u) => {
    if (!l.text || !c.low[u].includes(must) || (p.shape !== 'text' && !/\d/.test(l.text))) return;
    if (p.near[UNDER] !== ANY && p.near[UNDER] !== underOf(c.o.info[l.at].section, c)) return;
    for (const m of l.text.matchAll(test)) {
      const text = m[1].trim();
      if (shape(text, c) !== p.shape || !/[\p{L}\p{N}]/u.test(text) || NOTHING.test(text) || text.length > 400) continue;
      const { near } = signature(u, c);
      // It was the only one with this label. Is there another one today?
      const here = p.near.every((t, i) => t === ANY || t === near[i]);
      if (!here && !(p.only && [OWN, HEAD, ROW, PREV].every((i) => p.near[i] === near[i]))) break;
      if (here) there = true;
      const from = m.index + m[0].indexOf(m[1], p.before ? 1 : 0);
      hits.push({ text, i: c.o.nodes[l.parts.findLast(([start]) => start <= from)?.[1] ?? l.at].i });
      const more = twice?.exec(l.text.slice(m.index + m[0].length));
      if (more) hits.push({ text: more[1] });
    }
  });
  const one = there && hits.every((h) => low(h.text) === low(hits[0].text));
  return { there, sure: one, text: one ? hits[0].text : '', i: one ? hits[0].i : undefined };
}

/** Is this text so special that it can hardly stand on the page by chance? */
const special = (s) => (/\d/.test(s) ? s.replace(/\D/g, '').length >= 4 && !/^(1[89]|20)\d\d$/.test(s) : words(s).length >= 3 || s.length >= 14);

const trim = (s) => s.replace(/^[\s("'“”‘’[*_`]+/, '').replace(/[\s.,;:!?)"'“”‘’\]*_`]+$/, '');

/**
 * Remembers where the pieces of an answer stood on the page.
 * @param {object} snap the page the answer was read from
 * @param {string} answer as short as possible
 * @param {{goal?: string, inputs?: Record<string, string>, data?: any, tag?: string, old?: object | null}} [o]
 *   `data`: the answer in a form, `tag`: which form that is, `old`: what was remembered before
 * @returns {{say: string, form?: any, tag?: string, facts: object[]} | null} nothing if a piece of the answer does not stand on the page
 */
export function remember(snap, answer, { goal = '', inputs = {}, data, tag = '', old = null } = {}) {
  const c = context(outline(snap), goal, inputs);
  // The cheapest, the most: nobody knows today which one that is tomorrow. The latest version is fine, if it does not stand in a list.
  if (MOST.test(c.goal.replace(/\b(latest|newest)\b/gi, ''))) return null;
  const all = c.low.join('\n');
  const facts = [];
  const locate = (text) => {
    for (const t of new Set([flat(text), trim(flat(text))])) {
      if (!t || t.length > 300 || !all.includes(t.toLowerCase())) continue;
      // The package "curl" has the licence "curl", but the next one is not licensed under its own name.
      if (c.list.some(([k]) => low(inputs[k]) === low(t))) return null;
      // "Which is older, A or B?" That is a choice, not something that stands on the page.
      if (keys(t).length && keys(t).every((w) => keys(c.goal).includes(w))) return null;
      const known = facts.findIndex((f) => f.was === t);
      if (known >= 0) return { n: known + 1, t };
      const places = placesOf(t, c);
      if (!places.length) continue;
      facts.push({ was: t, sure: special(t) || places.some((p) => fitsQuestion(p, t, c) > 0), places });
      return { n: facts.length, t };
    }
    return null;
  };

  const say = template(flat(answer), c, locate, facts);
  let form;
  if (say && data !== undefined) { try { form = formOf(data, [], (v, path) => leaf(v, path, c, locate)); } catch { form = undefined; } }
  return merge(old, say ? { say, ...(form === undefined ? {} : { form, tag }), facts } : null, answer, c);
}

/** Words of the question at the beginning and at the end of an answer, and what is between them. */
function edges(answer, c) {
  const bits = answer.split(/(\s+)/);
  const word = (t) => !/\d/.test(t) && /\p{L}{2}/u.test(t) && keys(t).length > 0 && keys(t).every((w) => c.ask.some((q) => same(w, q)));
  let from = 0;
  let to = bits.length;
  while (from < to - 2 && word(bits[from])) from += 2;
  while (to > from + 2 && word(bits[to - 1])) to -= 2;
  return [answer, bits.slice(0, from).join(''), bits.slice(from, to).join(''), bits.slice(to).join('')];
}

/** The answer with its facts taken out: "Born on {1} in {2}". Nothing if a word of it cannot be explained. */
function template(answer, c, locate, facts) {
  if (!answer || answer.length > 600) return '';
  // "MIT license" is "MIT" next to a word of the question. The next one may be "Apache-2.0 license".
  const [, lead, core, trail] = edges(answer, c);
  for (const t of new Set([core, answer])) {
    const at = locate(t);
    if (at) return t === answer ? answer.replace(at.t, () => `{${at.n}}`) : `${lead}${t.replace(at.t, () => `{${at.n}}`)}${trail}`;
  }
  const ask = [...keys(c.goal), ...Object.values(c.inputs).flatMap((v) => keys(v))];
  const tokens = [...answer.matchAll(/\S+/g)].slice(0, 60).map((m) => ({ from: m.index, to: m.index + m[0].length, t: trim(m[0]) || m[0] }));
  const said = (t) => { const k = keys(t); return k.length ? k.every((w) => ask.includes(w) || (!/\d/.test(w) && ask.some((q) => close(q, w) > 0.8))) : PLAIN.test(t) || !/[\p{L}\p{N}]/u.test(t); };
  const spans = [];
  const left = [];
  for (let i = 0; i < tokens.length;) {
    if (said(tokens[i].t)) { i++; continue; }
    if (/\p{L}{2,}:$/u.test(answer.slice(tokens[i].from, tokens[i].to))) { left.push(tokens[i++].t); continue; }
    // The longest piece that stands on the page in one place.
    let j = Math.min(tokens.length, i + 30) - 1;
    let hit = null;
    for (; j >= i && !hit; j--) if (!PLAIN.test(tokens[j].t)) hit = locate(answer.slice(tokens[i].from, tokens[j].to));
    if (hit) { const from = answer.indexOf(hit.t, tokens[i].from); spans.push({ from, to: from + hit.t.length, n: hit.n }); i = j + 2; } else left.push(tokens[i++].t);
  }
  // "Ann, Ben and Cem": the next page may have four of them, or two.
  if (!spans.length || spans.some((s, i) => i && JOINS.test(answer.slice(spans[i - 1].to, s.from)))) return '';
  const labels = keys(facts.flatMap((f) => f.places.map(around)).join(' '));
  if (left.some((t) => /\d/.test(t) || !keys(t).length || !keys(t).every((w) => labels.some((l) => same(l, w))))) return '';
  let say = '';
  let end = 0;
  for (const s of spans) { say += `${slot(answer.slice(end, s.from), c)}{${s.n}}`; end = s.to; }
  say += slot(answer.slice(end), c);
  // "Moby-Dick" instead of "Moby Dick" would stay in the sentence when somebody asks about Dracula.
  const rest = keys(noSlots(say));
  const mine = keys(c.goal);
  if (Object.values(c.inputs).some((v) => keys(v).some((w) => !mine.includes(w) && rest.some((r) => r === w || close(r, w) > 0.7)))) return spans.length === 1 ? `{${spans[0].n}}` : '';
  return say;
}

/** The same form with every value replaced by what `f` makes of it. */
function formOf(x, path, f) {
  if (x && typeof x === 'object' && !Array.isArray(x)) return { all: Object.fromEntries(Object.entries(x).map(([k, v]) => [k, formOf(v, [...path, k], f)])) };
  return f(x, path);
}
const fillForm = (x, fill) => (x.all ? Object.fromEntries(Object.entries(x.all).map(([k, v]) => [k, fillForm(v, fill)])) : x.number ? number(fill(x.number)) : fill(x.text));

/** One value of the form: a text of the page, a number of the page, or an input of the task. */
function leaf(v, path, c, locate) {
  // The name of the field belongs to the question: { "price": 12.5 }.
  const was = c.ask;
  c.ask = [...new Set([...was, ...keys(path.join(' '), true)])];
  try {
    if (typeof v === 'string') {
      const own = c.list.find(([k]) => low(c.inputs[k]) === low(v));
      const at = own ? null : locate(v);
      if (own || at) return { text: `{${own ? own[0] : at.n}}` };
    }
    if (typeof v === 'number') {
      const spelled = new Set(c.L.flatMap((l) => [...l.text.matchAll(/[-−]?\d+(?:[.,]\d+)*/g)].map((m) => m[0]).filter((t) => number(t) === v)));
      for (const t of [...spelled].slice(0, 4)) { const at = locate(t); if (at) return { number: `{${at.n}}` }; }
    }
  } finally { c.ask = was; }
  throw new Error('only an AI can fill this in');
}

/** Puts together what is known from before and what was seen today. A place that misled is dropped. */
function merge(old, now, answer, c) {
  if (!old) return now;
  const today = (f) => f.places.map((p) => ({ p, r: readAt(p, c) }));
  if (now && now.facts.length === old.facts.length) {
    const facts = now.facts.map((f, i) => {
      const before = today(old.facts[i]);
      const right = before.filter((x) => x.r.sure && low(x.r.text) === low(f.was));
      const kept = before.filter((x) => !x.r.there || right.includes(x)).map((x) => x.p);
      const wider = f.places.flatMap((p) => old.facts[i].places.map((q) => general(q, p))).filter((p) => p && leads(p, f.was, c));
      const places = [...new Map([...wider, ...f.places, ...kept].map((p) => [JSON.stringify(p), p])).values()].slice(0, 6);
      // The AI and the place said the same new thing: from now on the place alone is enough.
      return { ...f, sure: f.sure || (right.length > 0 && (old.facts[i].sure || low(f.was) !== low(old.facts[i].was))), places };
    });
    return { ...now, facts };
  }
  if (now) return now;
  // Today's answer could not be placed. What was known stays, unless it says something else.
  const wrong = old.facts.some((f) => today(f).some((x) => x.r.there && !(x.r.sure && low(answer).includes(low(x.r.text)))));
  return wrong ? null : old;
}

/**
 * Reads the answer where it stood last time.
 * @param {object} snap the page as it is now
 * @param {{say: string, form?: any, tag?: string, facts: object[]}} at from remember
 * @param {{goal?: string, inputs?: Record<string, string>}} [o]
 * @returns {{sure: boolean, answer: string, data?: any, words: string, where: string, i?: number}} `sure` only if nobody has to look again.
 *   `words` are the labels of the place, a good hint for whoever does. `where` is the place in words.
 */
export function reread(snap, at, { goal = '', inputs = {} } = {}) {
  const c = context(outline(snap), goal, inputs);
  const got = at.facts.map((f) => {
    const l = f.places.map((p) => ({ p, ...readAt(p, c) })).filter((r) => r.there);
    return { sure: f.sure && l.length > 0 && l.every((r) => r.sure && low(r.text) === low(l[0].text)), text: l[0]?.text || '', p: l[0]?.p || f.places[0], i: l[0]?.i };
  });
  const values = { ...inputs, ...Object.fromEntries(got.map((g, i) => [i + 1, g.text])) };
  const fill = (t) => t.replace(/\{(\w+)\}/g, (m, k) => values[k] ?? m);
  const plain = (t) => t.replace(/\{[#@%]\}/g, '…');
  const names = (p) => [PREV, ROW, HEAD, GROUP, OWN].map((i) => p.near[i]).filter((x) => /\p{L}/u.test(noSlots(x)));
  const sure = got.every((g) => g.sure);
  const say = ({ near, before }) => {
    const next = [near[PREV], noSlots(before), near[ROW], near[HEAD], near[OWN]].find((x) => /\p{L}{2}/u.test(noSlots(x)));
    return [/\p{L}/u.test(noSlots(near[UNDER])) ? `under "${cut(plain(near[UNDER]), 50)}"` : '', next ? `next to "${cut(plain(next).trim(), 50)}"` : ''].filter(Boolean).join(', ');
  };
  return {
    sure, answer: sure ? fill(at.say) : '', i: got[0]?.i,
    ...(sure && at.form ? { data: fillForm(at.form, fill) } : {}),
    words: [...new Set(got.flatMap((g) => [fill(g.p.near[UNDER]), ...names(g.p)].map((t) => noSlots(t).trim())))].filter((t) => t !== ANY).join(' '),
    where: [...new Set(got.map((g) => say(g.p)))].filter(Boolean).join(' and '),
  };
}

/** Does every place show this input? Then the answer follows it, even if no step used it. */
export const shows = (at, name) => Boolean(at?.facts.length) && at.facts.every((f) => f.places.every((p) => around(p).includes(`{${name}}`)));
