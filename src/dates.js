/** Dates in the many ways people and websites write them. */

/** Turns "June 14, 2027", "14.6.2027" or "3 pm" into what date and time fields want. */
export function dateValue(role, text, now = new Date()) {
  const t = String(text).trim();
  const two = (x) => String(x).padStart(2, '0');
  const clock = /(\d{1,2})(?::(\d{2}))?\s*(am|pm)?\s*$/i.exec(t);
  const time = () => { if (!clock) return ''; let h = Number(clock[1]) % (clock[3] ? 12 : 24); if (/pm/i.test(clock[3] || '')) h += 12; return `${two(h)}:${clock[2] || '00'}`; };
  if (role === 'time') return /^\d{2}:\d{2}/.test(t) ? t.slice(0, 5) : time();
  let d = /^(\d{4})-(\d{1,2})(?:-(\d{1,2}))?/.exec(t)?.slice(1);
  if (!d) { const m = /^(\d{1,2})\.(\d{1,2})\.(\d{2,4})/.exec(t); if (m) d = [m[3].length === 2 ? `20${m[3]}` : m[3], m[2], m[1]]; }
  if (!d) { const x = new Date(/\d{4}/.test(t) ? t : `${t} ${now.getFullYear()}`); if (Number.isNaN(x.getTime())) return ''; if (!/\d{4}/.test(t) && x < new Date(now.getFullYear(), now.getMonth(), now.getDate())) x.setFullYear(x.getFullYear() + 1); d = [x.getFullYear(), x.getMonth() + 1, x.getDate()]; }
  if (role === 'month') return `${d[0]}-${two(d[1])}`;
  const day = `${d[0]}-${two(d[1])}-${two(d[2] || 1)}`;
  return role === 'datetime' ? `${day}T${/T\d{2}:\d{2}/.exec(t)?.[0].slice(1) || (/:|am|pm/i.test(t) ? time() : '') || '12:00'}` : day;
}

const MONTH = '(jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*';
const LIKE = new RegExp(`\\b${MONTH}\\.?\\s+\\d|\\d(st|nd|rd|th)?\\.?\\s+(of\\s+)?${MONTH}|\\b\\d{1,2}[./-]\\d{1,2}[./-]\\d{2,4}\\b|\\b\\d{4}-\\d{2}-\\d{2}\\b`, 'i');
/** The day a text names, as 2027-06-14, or nothing if it is not a date. */
export const day = (text) => (LIKE.test(text) ? dateValue('date', String(text).replace(/(\d)(st|nd|rd|th)\b/i, '$1').replace(/\bof\b/i, '')) : '');

/** The same day in the forms that fields ask for. */
export const DATE_FORMS = {
  iso: (v) => day(v),
  us: (v) => { const [y, m, d] = day(v).split('-'); return d && `${m}/${d}/${y}`; },
  uk: (v) => { const [y, m, d] = day(v).split('-'); return d && `${d}/${m}/${y}`; },
  eu: (v) => { const [y, m, d] = day(v).split('-'); return d && `${d}.${m}.${y}`; },
  short: (v) => { const [y, m, d] = day(v).split('-'); return d && `${Number(m)}/${Number(d)}/${y}`; },
};
