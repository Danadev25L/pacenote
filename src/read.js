/** Reading: the parts of a page's text that are about a question. */
import { compare, MOST } from './compare.js';
import { lines, outline } from './outline.js';
import { cut } from './text.js';
import { close, groups, keys, tokens } from './words.js';

const VALUE = /how (many|much|old|long|far)|price|cost|when|date|year|number|score|rating|percent|population|size/i;

/** How long a passage may get, in characters. */
const LONG = 450;
/** Long paragraphs in parts that end where a sentence ends. */
const PART = new RegExp(`.{1,${LONG}}(?:[.!?;]["'”’)\\]]*(?= )|$)|.{1,${LONG}}(?= |$)|.{1,${LONG}}`, 'g');
const parted = (t) => (t.length <= LONG * 1.3 ? [t] : t.match(PART).map((x) => x.trim()));

/** The page as blocks of plain text, each with the heading it stands under and the row it belongs to. */
export function blocks(snap, o = outline(snap)) {
  const out = [];
  let cur = null;
  const isTable = (at) => at >= 0 && o.nodes[at].k === 'box' && o.nodes[at].r === 'table';
  for (const { at, text, parts } of lines(o)) {
    const n = o.nodes[at];
    const { section, region, item, list } = o.info[at];
    const nav = region >= 0 && /^(navigation|contentinfo|banner)$/.test(o.nodes[region].r);
    const key = `${item}|${section}`;
    const head = n.k === 'heading';
    // A link or a button of its own is set apart from what stands before it.
    const alone = n.k === 'control' && parts.length === 1;
    const whole = n.k === 'control' && n.v && n.n && n.v !== n.n ? `${n.n}: ${n.v}` : text;
    for (const t of parted(whole)) {
      if (!t) continue;
      // To compare rows, "star 204 fork 31" is needed in its pieces.
      const bits = t === text ? parts.map(([from], i) => t.slice(from, parts[i + 1]?.[0]).trim()).filter(Boolean) : [t];
      if (!head && cur && cur.key === key && cur.text.length + t.length < LONG * 1.3) {
        cur.text += `${alone ? ' ·' : ''} ${t}`;
        cur.bits.push(...bits);
      } else {
        cur = { key, at, text: t, section, head, nav, list: item < 0 ? -1 : list >= 0 && isTable(o.nodes[list].p) ? o.nodes[list].p : list, item, bits, link: alone, th: true };
        out.push(cur);
      }
      cur.th &&= Boolean(n.th);
      if (n.c !== undefined) { cur.cells ??= []; cur.cells[n.c] = cur.cells[n.c] ? `${cur.cells[n.c]} ${t}` : t; }
      if (head) cur = null;
    }
  }
  return out;
}

/** Cards often stand three to a row, so the page has many short lists that look alike. Together they are one. */
function joined(o) {
  const isBox = (at, r) => at >= 0 && o.nodes[at].k === 'box' && o.nodes[at].r === r;
  const family = (l) => {
    const { p } = o.nodes[l];
    if (isBox(p, 'item') && isBox(o.nodes[p].p, 'list')) return `in ${o.nodes[p].p}`;
    const item = o.kids[l].find((k) => isBox(k, 'item'));
    return item === undefined ? `${l}` : `${p} ${o.kids[item].slice(0, 6).map((k) => o.nodes[k].k + (o.nodes[k].r || '')).join()}`;
  };
  const count = new Map();
  const of = new Map();
  o.nodes.forEach((n, at) => { if (isBox(at, 'list')) { const f = family(at); of.set(at, f); count.set(f, (count.get(f) || 0) + 1); } });
  return (l) => (count.get(of.get(l)) > 1 ? of.get(l) : l);
}

/** The lists and tables of a page. In the text of a row, what every row repeats ("In stock", "Add to cart") is left out. */
function lists(o, all, ask) {
  const found = new Map();
  const home = joined(o);
  all.forEach((b, i) => { if (b.list < 0 || b.nav) return; const list = home(b.list); const l = found.get(list) || new Map(); const r = l.get(b.item) || []; r.push(i); l.set(b.item, r); found.set(list, l); });
  // A picture, a title and a link often say the same three times.
  const once = (l) => l.filter((t, i) => { const short = t.replace(/\s*(\.\.\.|…)$/, ''); return !l.some((x, k) => k !== i && x.startsWith(short) && (x.length > t.length || k < i)); });
  return [...found.values()].map((l) => {
    const rows = [...l.values()].map((at) => {
      const cells = at.some((i) => all[i].cells) ? [] : undefined;
      if (cells) for (const i of at) all[i].cells?.forEach((t, c) => { cells[c] = cells[c] ? `${cells[c]} ${t}` : t; });
      return { at, cells, title: all[at.find((i) => all[i].head)]?.text, bits: at.flatMap((i) => all[i].bits), th: at.every((i) => all[i].th) };
    });
    const seen = new Map();
    for (const r of rows) for (const t of new Set(r.bits)) seen.set(t, (seen.get(t) || 0) + 1);
    const dull = (t) => seen.get(t) > 3 && seen.get(t) >= 0.6 * rows.length && !/\d/.test(t) && !keys(t).some((w) => ask.includes(w));
    const data = rows.filter((r) => !r.th);
    const same = [...seen.keys()].filter((t) => dull(t) && data.every((r) => r.bits.includes(t)));
    for (const r of rows) {
      const bits = once(r.bits.filter((t) => !same.includes(t)));
      r.less = bits.length < r.bits.length;
      r.full = (r.less ? bits.join(' · ') : r.at.map((i) => all[i].text).join(' ')).replace(/\s+/g, ' ');
      r.text = cut(once(r.bits.filter((t) => !dull(t))).join(' · ').replace(/\s+/g, ' '), 220);
    }
    return { head: rows.find((r) => r.th)?.cells, rows: data, all: rows, same };
  }).filter((l) => l.rows.length >= 3);
}

/** What can be shown of a page: its blocks, but every row of a list as one line, and what all rows repeat only once. */
function units(o, raw, tables) {
  const row = new Map();
  for (const l of tables) for (const r of l.all) { r.units = []; for (const i of r.at) row.set(i, [l, r]); }
  const all = [];
  raw.forEach((b, i) => {
    const [l, r] = row.get(i) || [];
    if (!l) { all.push(b); return; }
    const { section } = o.info[b.item];
    // A long comment stays in its parts, and a part of the page with a heading is no row of a list.
    if (r.full.length > LONG * 1.3 || (r.title && !r.less)) { r.units.push(all.length); all.push(b); } else if (i === r.at[0]) { r.units.push(all.length); all.push({ ...b, text: r.full, section, head: false, link: b.link && r.at.length === 1 }); }
    if (r === l.all.at(-1) && i === r.at.at(-1) && l.same.length) all.push({ ...b, text: `(in every row: ${l.same.join(' · ')})`, section, head: false, link: false });
  });
  return all;
}

/**
 * @param {object} snap
 * @param {string} question
 * @param {number} [budget] in tokens
 * @param {string} [labels] words that probably stand next to the answer
 */
export function passages(snap, question, budget = 900, labels = '') {
  const o = outline(snap);
  const raw = blocks(snap, o);
  const ask = [...new Set(keys(`${question} ${labels}`))];
  const found = lists(o, raw, ask);
  const all = units(o, raw, found);
  const df = new Map();
  const bags = all.map((b) => { const l = keys(b.text); for (const w of new Set(l)) df.set(w, (df.get(w) || 0) + 1); return l; });
  const mean = bags.reduce((a, l) => a + l.length, 0) / (bags.length || 1) || 1;
  const rare = (w) => Math.log(1 + (all.length + 1) / ((df.get(w) || 0) + 0.5));
  const score = all.map((b, i) => {
    // BM25, forgiving other word forms and words that mean the same.
    let s = 0;
    for (const q of ask) {
      let f = 0;
      for (const w of bags[i]) f += w === q ? 1 : close(w, q) > 0.8 ? 0.7 : groups(w).some((g) => groups(q).includes(g)) ? 0.35 : 0;
      s += rare(q) * ((f * 2.2) / (f + 1.2 * (0.25 + (0.75 * bags[i].length) / mean)));
    }
    if (/\d/.test(b.text) && VALUE.test(question)) s *= 1.15;
    // A lone link is the name of another page, not an answer.
    return (b.nav ? 0.4 : b.link && b.bits.length === 1 && bags[i].length < 5 ? 0.6 : 1) * s;
  });
  // A passage after a good heading is good as well.
  const headAt = new Map(all.map((b, i) => [b.at, i]).filter(([, i]) => all[i].head));
  all.forEach((b, i) => { const h = b.head ? undefined : headAt.get(b.section); if (h !== undefined) score[i] += 0.5 * score[h]; });

  // "Which is the cheapest?" is about a list as a whole, also about the rows that share no word with the question.
  const tables = MOST.test(question) ? found.map((l) => {
    const top = l.all.map((r) => Math.max(...r.units.map((i) => score[i]))).sort((a, b) => b - a).slice(0, 3);
    const digits = l.rows.filter((r) => /\d/.test(r.text)).length / l.rows.length;
    return { ...l, worth: (top.reduce((a, x) => a + x, 0) / top.length + 1) * (0.4 + digits) * Math.min(1, 0.4 + l.rows.length / 15) };
  }).sort((a, b) => b.worth - a.worth) : [];
  const facts = tables.filter((t) => t.worth > 0.3 * tables[0].worth).slice(0, 5).map((t) => compare(t, question)).filter(Boolean).sort((a, b) => b.fits - a.fits).filter((f, i) => !i || f.fits).slice(0, 2).map((f) => f.text).join('\n');

  // A page that is only a little too long is better shown as it is, without menus that have nothing to do with the question.
  const menu = all.map((b, i) => !b.head && !score[i] && bags[i].length < 6 && (b.nav || (b.link && b.bits.length === 1)));
  const rest = all.reduce((a, b, i) => a + (menu[i] ? 0 : tokens(b.text)), 0);
  const short = facts ? [facts] : [];
  for (let i = 0; i < all.length; i++) {
    let end = i;
    while (menu[end]) end++;
    if (end - i >= 8 && rest >= 100) { short.push(`(menu: ${all.slice(i, i + 3).map((b) => b.text).join(' · ')} … +${end - i - 3})`); i = end - 1; } else short.push(all[i].head ? `# ${all[i].text}` : all[i].text);
  }
  const whole = short.join('\n');
  if (tokens(whole) <= budget * 1.2) return whole || '(no text)';

  const keep = new Map();
  const heads = new Set();
  let spent = tokens(facts);
  /** The heading to print above a passage, unless the passage begins with it. */
  const above = (i, text) => { const h = all[i].section; return h < 0 || text.startsWith(o.nodes[h].n.slice(0, 40)) ? -1 : h; };
  const take = (i, text = all[i].text) => {
    if (keep.has(i)) return true;
    const h = above(i, text);
    const c = tokens(text) + 1 + (h >= 0 && !heads.has(h) ? tokens(o.nodes[h].n) + 2 : 0);
    if (spent + c > budget) { if (keep.size) return false; text = cut(text, budget * 4); }
    spent += c;
    heads.add(h);
    keep.set(i, text);
    return true;
  };

  const order = all.map((_, i) => i).filter((i) => !all[i].head).sort((a, b) => score[b] - score[a] || a - b);
  const best = (limit) => { let misses = 0; for (const i of order) { if ((keep.size && score[i] <= 0) || spent >= limit) break; if (!take(i) && ++misses > 30) break; } };
  if (tables.length) {
    best(budget * 0.35);
    let end = -1;
    let more = 0;
    for (const r of tables[0].all) {
      if (r.units.some((i) => keep.has(i))) continue;
      if (!more && take(r.units[0], r.text)) { r.units.slice(1).forEach((i) => keep.set(i, '')); [end] = r.units; } else more++;
    }
    if (more && end >= 0) keep.set(end, `${keep.get(end)}\n… +${more} rows that did not fit`);
  }
  best(budget);

  const out = facts ? [facts] : [];
  let head = -1;
  for (const i of [...keep.keys()].sort((a, b) => a - b)) {
    const text = keep.get(i);
    if (!text) continue;
    const h = above(i, text);
    if (h !== head && h >= 0) out.push(`# ${o.nodes[h].n}`);
    head = h;
    out.push(text);
  }
  return out.join('\n').slice(0, budget * 6) || '(no text)';
}
