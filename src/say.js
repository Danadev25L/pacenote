/**
 * The small language the AI answers in: one command per line, such as
 *
 *   type 13 Lisbon
 *   click 14
 *   next: list of flights, cheapest
 *
 * Plain lines cost fewer tokens than JSON and even small models get them right.
 */
const ACT = `click 12
type 13 the text         replaces what is in the field; add +enter at the end to press Enter after it
select 14 the option
press Escape             any key or chord, such as Control+A
click "June 14"          things without a number are clicked by quoting their text`;

export const RULES = `Commands, one per line:
${ACT}
hover 12                 also: doubleclick 12, drag 15 to 16, upload 17 /path/file.png
find <words>             the notes show only part of a big page; this searches all of it
read <question>          gives you the text of the page that is about your question
scroll down              also: scroll up, back, forward, reload, wait
open https://...`;

/** The commands that make sense for one single action on a recorded page. */
export const RULES_ONE = `Commands:
${ACT}`;

const VERBS = {
  __proto__: null, // so that "constructor" is no command
  click: 'click', tap: 'click', doubleclick: 'doubleclick', dblclick: 'doubleclick', hover: 'hover', type: 'type', fill: 'type', enter: 'type', write: 'type', select: 'select', choose: 'select', check: 'click', uncheck: 'click', press: 'press', key: 'press',
  scroll: 'scroll', back: 'back', forward: 'forward', reload: 'reload', wait: 'wait', open: 'open', goto: 'open', navigate: 'open', find: 'find', search: 'find', read: 'read', drag: 'drag', upload: 'upload', done: 'done', fail: 'fail', ask: 'ask', note: 'note',
};

const unquote = (s) => { const m = /^(["'“‘])([\s\S]*)(["'”’])$/.exec(s.trim()); return m ? m[2] : s.trim(); };

/** Reads a target: a number like 12, [12] or e12, or a quoted text. Returns what is left of the line too. */
function target(rest) {
  let m = /^\[?(?:ref=|#|e(?=\d))?(\d+)\]?[\s:,]*/.exec(rest);
  if (m) return [{ i: Number(m[1]) }, rest.slice(m[0].length)];
  m = /^(["“'‘])(.+?)["”'’](?=\s|$)\s*/.exec(rest);
  if (m) return [{ text: m[2] }, rest.slice(m[0].length)];
  return [null, rest];
}

/**
 * @param {string} answer
 * @returns {{do: {verb: string, i?: number, text?: string, value?: string, enter?: boolean, to?: object}[], next: string, note: string}}
 */
export function parse(answer) {
  const out = { do: [], next: '', note: '' };
  const prose = new Set();
  let plain = false;
  const lines = String(answer).replace(/```\w*/g, '').split('\n');
  for (let at = 0; at < lines.length; at++) {
    const raw = lines[at].trim().replace(/^(?:[-*•]|\d+[.)])\s+/, '').replace(/^`|`$/g, '');
    if (!raw) continue;
    const label = /^(next|note|why|plan|think)\s*:\s*(.*)$/i.exec(raw);
    if (label) { const k = label[1].toLowerCase(); if (k === 'next') out.next = label[2]; else out.note += (out.note ? ' ' : '') + label[2]; continue; }
    const m = /^([a-z]+(?:[ _-]click)?)\b[:(]?\s*([\s\S]*?)\)?$/i.exec(raw);
    const verb = m && VERBS[m[1].toLowerCase().replace(/[ _-]/g, '')];
    if (!verb) continue;
    let rest = m[2];
    if (/\($/.test(raw.slice(0, m[1].length + 1)) === false && raw.endsWith(')')) rest = raw.slice(m[1].length).replace(/^[:\s]+/, '');
    const c = { verb };
    if (verb === 'done' || verb === 'fail' || verb === 'ask') {
      // The last answer may run over several lines.
      const more = [];
      while (at + 1 < lines.length && !/^\s*(next|note)\s*:/i.test(lines[at + 1])) more.push(lines[++at]);
      c.value = [rest, ...more].join('\n').trim();
    } else if (verb === 'note') { out.note += (out.note ? ' ' : '') + rest; continue; } else if (/^(find|read|open|press|scroll|wait)$/.test(verb)) c.value = unquote(rest); else if (/^(back|forward|reload)$/.test(verb)) { /* nothing more to know */ } else {
      let t;
      [t, rest] = target(rest);
      // "type Lisbon into 13" is understood as well.
      const turned = !t && /^(["“']?)([\s\S]+?)["”']?\s+(?:in(?:to)?|on|from|for)\s+(\[?e?\d+\]?|["“].+["”])\s*$/.exec(rest);
      if (turned) { [t] = target(turned[3]); rest = turned[2]; }
      const reversed = t?.text && /^(?:in(?:to)?|on|from|for)\s+(\[?e?\d+\]?|["“].+["”])\s*$/.exec(rest);
      if (reversed) { rest = t.text; [t] = target(reversed[1]); }
      if (!t) { if (verb === 'click' && rest) t = { text: unquote(rest) }; else continue; }
      Object.assign(c, t);
      if (verb === 'drag') { [c.to] = target(rest.replace(/^(to|onto|->)\s+/i, '')); if (!c.to) continue; } else if (verb === 'type' || verb === 'select' || verb === 'upload') {
        const enter = /\s*\+\s*enter\s*$/i.exec(rest);
        if (enter && verb === 'type') { c.enter = true; rest = rest.slice(0, enter.index); }
        c.value = unquote(rest.replace(/^(=|:|->|with|to)\s+/i, ''));
      }
    }
    out.do.push(c);
    if (c.i === undefined && /^[A-Z]/.test(raw)) prose.add(c); else if (/^[a-z]/.test(raw)) plain = true;
  }
  // "Search the shop for shoes." next to real commands is a sentence about them, not a command.
  if (plain) out.do = out.do.filter((c) => !prose.has(c));
  return out;
}

/** The other way round: a command as a short line for the history. */
export function tell(c, name = '') {
  const t = name ? `"${name}"` : c.text ? `"${c.text}"` : c.i ? `[${c.i}]` : '';
  switch (c.verb) {
    case 'type': return `typed "${c.value}" into ${t}${c.enter ? ' and pressed Enter' : ''}`;
    case 'select': return `chose "${c.value}" in ${t}`;
    case 'click': return `clicked ${t}`;
    case 'press': return `pressed ${c.value}`;
    case 'open': return `opened ${c.value}`;
    case 'find': return `searched the page for "${c.value}"`;
    case 'read': return `read about "${c.value}"`;
    case 'scroll': return `scrolled ${c.value || 'down'}`;
    default: return `${c.verb} ${t}${c.value ? ` ${c.value}` : ''}`.trim();
  }
}
