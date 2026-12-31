/**
 * Comparing the rows of a list. Language models are bad at finding the largest number
 * in a long list, and a long list does not fit into a short text. Code is good at both.
 */
import { cut } from './text.js';
import { close, keys } from './words.js';

/** Questions that can only be answered by looking at all the rows of a list. */
export const MOST = /\b(cheap|expensive|most|least|worst|top|(?:more|less|fewer|later|earlier|older|newer|higher|lower) than|(?:under|over|below|above|between|at least|at most|up to) \W?\d+|(?!(?:interest|request|suggest|conquest|harvest|contest|digest|protest|arrest|budapest|bucharest|everest|manifest|invest|forest|honest|modest|guest|quest|attest|detest|(?:north|south|mid)?west|crest|chest|priest|tempest|ingest|vest|pest|nest|rest|unrest|test|zest|jest|fest)\b)\w+est)\b/i;

const LOW = /\b(cheap\w*|low(?:er|est)|least|less|few(?:er|est)|small(?:er|est)|short(?:er|est)|earl(?:ier|iest)|old(?:er|est)|under|below|light(?:er|est)|near(?:er|est)|clos(?:er|est))\b/i;
const HIGH = /\b(expensive|high(?:er|est)|most|more|larg(?:er|est)|big(?:ger|gest)|tall(?:er|est)|long(?:er|est)|great(?:er|est)|new(?:er|est)|latest|top|over|above|heav(?:ier|iest))\b/i;
const LIMIT = /\b(under|below|less than|fewer than|cheaper than|lower than|at most|up to|over|above|more than|higher than|at least)\s+([$€£¥₹]?)\s?(\d[\d.,]*)/i;
const MONEY = /price|cost|cheap|expensive|pay|spend|money|[$€£¥₹]|\b(dollar|euro|pound|usd|eur|gbp)s?\b/i;
/** What a comparing word is about, when the question does not say it. */
const ABOUT = [
  [/\b(inhabitants?|people|populous|populated)\b/i, /population/i],
  [/\b(tall|high)(er|est)?\b/i, /height|elevation|altitude/i],
  [/\blong(er|est)?\b/i, /length|duration|distance/i],
  [/\b(big|large|small)(g?er|g?est|st)?\b/i, /size|area|population/i],
  [/\b(new|old|late|earl|young)(er|est|st|ier|iest)?\b/i, /date|year|released|built|founded|created|updated|published|completed|age\b/i],
  [/\bheav(y|ier|iest)\b|\blight(er|est)\b/i, /weight|mass/i],
  [/\b(fast|slow)(er|est)?\b/i, /speed|time/i],
];
const DIGITS = String.raw`[-−+]?\d(?:[\d.,]*\d)?(?:[eE]\+?\d+)?`;
const NUMBER = new RegExp(String.raw`([$€£¥₹]\s?)?(?<![\p{L}\d.,])(${DIGITS})(?!\d)(?:\s?([$€£¥₹%]|\p{L}{2,}))?`, 'gu');
const TITLED = new RegExp(String.raw`(?<!\p{L})(\p{L}{3,})\s*(?:\([^)]{1,20}\))?\s*:\s*([$€£¥₹]?)\s?(${DIGITS})(?![\d:])`, 'gu');
const DATE = /\b(?:\d{4}-\d\d-\d\d|\d{1,2} (?:jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\.? \d{4}|(?:jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\.? \d{1,2},? \d{4})\b/i;
const MONTH = /^(?:jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*$/i;
const NOT_A_UNIT = /^(of|and|or|by|to|in|on|at|am|pm|st|nd|rd|th|the|for|from|with|is|out|via)$/i;

/** "2,717" is 2717, "1.299,00" is 1299, "3.4.5" is not a number. */
export function number(s, money) {
  const t = s.replace('−', '-');
  if (/^[-+]?\d{1,3}(,\d{3})+(\.\d+)?$/.test(t)) return Number(t.replace(/,/g, ''));
  if (/^[-+]?\d{1,3}(\.\d{3})+,\d+$|^[-+]?\d{1,3}(\.\d{3}){2,}$/.test(t) || (money && /^\d{1,3}\.\d{3}$/.test(t))) return Number(t.replace(/\./g, '').replace(',', '.'));
  return Number(/^[-+]?\d+,\d+$/.test(t) ? t.replace(',', '.') : t);
}

const MONEY_SIGN = /[$€£¥₹]/;
/** Is this cell only a value, such as "£12", "44" or "163 (+ 2 below ground)"? */
const only = (t) => /^[^\p{L}\d]{0,3}\d/u.test(t) && (t.match(/\p{L}/gu) || []).length < 0.6 * t.length;

/** The values in a row: by column in a table, by unit ("points", "£") anywhere else. */
function values(row, titled) {
  const out = new Map();
  const put = (key, v, t, day = false) => { if (!Number.isNaN(v) && !out.has(key)) out.set(key, { v, t, day }); };
  const units = (bit) => {
    const before = /^(\p{L}{3,})s?:?\s([\d.,]*\d)$/u.exec(bit.trim()); // "stars 1,204"
    if (before) return put(before[1].toLowerCase(), number(before[2]), before[2]);
    const titles = [...bit.matchAll(TITLED)]; // "Population: 84,000 Area (km2): 468"
    for (const m of titles) put(m[1].toLowerCase(), number(m[3], Boolean(m[2])), `${m[2]}${m[3]}`);
    for (const m of titles.length ? [] : bit.matchAll(NUMBER)) {
      if (/^\s*ago\b/.test(bit.slice(m.index + m[0].length)) || MONTH.test(m[3] || '')) continue;
      const unit = m[1]?.trim() || (m[3] && !NOT_A_UNIT.test(m[3]) ? m[3].toLowerCase().replace(/(?<=\p{L}{3})s$/u, '') : bit.trim() === m[0].trim() ? 'number' : '');
      if (unit) put(unit, number(m[2], MONEY_SIGN.test(unit)), unit === 'number' ? m[2] : m[0].trim());
    }
  };
  if (!row.cells) { row.bits.forEach(units); return out; }
  row.cells.forEach((t, col) => {
    const day = t.match(DATE)?.[0];
    if (day) return put(col, Date.parse(`${day.replace('.', '')} UTC`), day, true);
    if (!titled && !only(t)) return units(t);
    const m = only(t) && [...t.matchAll(NUMBER)][0];
    if (m) put(col, number(m[2], MONEY_SIGN.test(m[1] || m[3] || '')), `${m[1] || ''}${m[2]}${/[$€£¥₹%]/.test(m[3] || '') ? m[3] : ''}`);
  });
  return out;
}

/**
 * The lowest and highest rows of a list, and the rows on the right side of a limit.
 * @param {{head?: string[], rows: {cells?: string[], bits: string[], title?: string}[]}} list
 * @param {string} question
 * @returns {{text: string, fits: boolean} | undefined} nothing if there is nothing to compare
 */
export function compare(list, question) {
  // What a row is called: its first words that differ from row to row.
  const wordy = (t) => Boolean(t) && (t.match(/\p{L}/gu) || []).length >= 2 && !/^image: /.test(t) && !DATE.test(t);
  const rows = list.rows.filter((r) => !/^(grand |sub)?(totals?|sum|average|mean|overall)\b/i.test((r.cells || r.bits).find(wordy) || ''));
  if (rows.length < 3) return undefined;
  const table = rows.filter((r) => r.cells).length > rows.length / 2;
  const got = rows.map((r) => values(r, Boolean(list.head)));
  const ask = keys(question);
  const columns = new Map();
  got.forEach((g, k) => g.forEach((x, key) => { const l = columns.get(key) || []; l.push({ ...x, k }); columns.set(key, l); }));

  const seen = new Map();
  for (const r of rows) for (const t of new Set(r.bits)) seen.set(t, (seen.get(t) || 0) + 1);
  const own = (t) => wordy(t) && seen.get(t) <= Math.max(1, 0.3 * rows.length);
  let called = -1;
  for (let c = 0; table && c < 6 && called < 0; c++) { const l = rows.map((r) => r.cells?.[c]).filter(wordy); if (l.length >= 0.7 * rows.length && new Set(l).size >= 0.8 * l.length) called = c; }
  // Cards mostly have a heading each.
  const titles = rows.map((r) => r.title).filter(Boolean);
  const titled = titles.length >= 0.7 * rows.length && new Set(titles).size >= 0.8 * titles.length;
  const nameOf = (k) => { const r = rows[k]; return cut((called >= 0 && r.cells?.[called]) || (titled && r.title) || (r.cells ? r.cells.filter(Boolean).slice(0, 2).join(' ') : r.bits.find(own)) || r.bits[0], 60); };

  const limit = question.match(LIMIT);
  const less = limit && /under|below|less|fewer|cheaper|lower|most|up to/i.test(limit[1]);
  const low = LOW.test(question);
  const high = HIGH.test(question);
  const lines = [];
  for (const [key, l] of columns) {
    if (l.length < 3 || l.length < 0.4 * rows.length || new Set(l.map((x) => x.v)).size < 2) continue;
    if (l.every((x, i) => !i || x.v === l[i - 1].v || x.v === l[i - 1].v + 1)) continue; // only counts the rows
    const label = typeof key === 'number' ? list.head?.[key] || `column ${key + 1}` : key;
    const fits = ABOUT.some(([word, title]) => word.test(question) && title.test(label)) || (MONEY_SIGN.test(label + l[0].t) && MONEY.test(question)) || keys(label).some((w) => ask.some((q) => close(w, q) > 0.8));
    // Some lists put the name in one row and the numbers in the next.
    const split = typeof key === 'string' && l.length <= 0.6 * rows.length && l.filter((x) => x.k && !got[x.k - 1].has(key)).length >= 0.8 * l.length;
    const name = (x) => nameOf(split && x.k ? x.k - 1 : x.k);
    if (new Set(l.map(name)).size < 0.5 * l.length) continue;
    const end = (dir) => {
      const v = l.reduce((a, x) => (dir * x.v > dir * a ? x.v : a), l[0].v);
      const all = l.filter((x) => x.v === v);
      return `${all[0].day ? (dir > 0 ? 'latest' : 'earliest') : dir > 0 ? 'highest' : 'lowest'} ${all[0].t} (${all.slice(0, 3).map(name).join('; ')}${all.length > 3 ? ` and ${all.length - 3} more` : ''})`;
    };
    let text = [...(low || !high ? [end(-1)] : []), ...(high || !low ? [end(1)] : [])].join(', ');
    if (limit && fits) {
      const to = limit[3].replace(/[.,]$/, '');
      const v = number(to, Boolean(limit[2]));
      const some = l.filter((x) => (less ? x.v < v || (/most|up to/i.test(limit[1]) && x.v === v) : x.v > v || (/least/i.test(limit[1]) && x.v === v)));
      text = `${some.length} of ${l.length} are ${limit[1].toLowerCase()} ${limit[2]}${to}${some.length ? `: ${some.slice(0, 15).map((x) => `${name(x)} ${x.t}`).join('; ')}${some.length > 15 ? ' …' : ''}` : ''}`;
    }
    lines.push({ fits, text: `- ${label}: ${text}${l.length < 0.9 * rows.length && !split ? ` (only ${l.length} rows have a number here)` : ''}` });
  }
  if (!lines.length) return undefined;
  const best = lines.filter((l) => l.fits);
  return { fits: best.length > 0, text: [`Worked out over ALL ${rows.length} rows of a list on this page, also those not shown below:`, ...(best.length ? best : lines).slice(0, 5).map((l) => l.text)].join('\n') };
}
