/** Turns the Markdown of these docs into HTML. It knows what the docs use and stops at everything else, so that nothing gets lost unseen. */

export const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);

/** The words of a heading or a link, without any marks. */
export const bare = (s) => s.replace(/<!--.*?-->/g, '').replace(/`([^`]*)`/g, '$1').replace(/\[([^\]]*)\]\([^)]*\)/g, '$1').replace(/\*\*/g, '').trim();

/** Names for headings, made the way GitHub does it, so that links work there and here. */
export function slugs() {
  const seen = new Map();
  return (heading) => {
    const s = bare(heading).toLowerCase().replace(/[^\p{L}\p{M}\p{N}\p{Pc}\- ]/gu, '').replace(/ /g, '-');
    const n = seen.get(s) ?? 0;
    seen.set(s, n + 1);
    return n ? `${s}-${n}` : s;
  };
}

/** Cuts a text into its blocks. */
export function blocks(md) {
  const lines = md.replace(/\r/g, '').split('\n');
  const slug = slugs();
  const out = [];
  let i = 0;
  const until = (stop) => { const from = i; while (i < lines.length && !stop(lines[i])) i++; return lines.slice(from, i); };
  while (i < lines.length) {
    const l = lines[i];
    if (!l.trim()) { i++; continue; }
    const fence = /^```(\w*)$/.exec(l);
    if (fence) { i++; const code = until((x) => x === '```'); i++; out.push({ kind: 'code', lang: fence[1], code: code.join('\n') }); continue; }
    const heading = /^(#{1,4}) (.+)$/.exec(l);
    if (heading) { i++; out.push({ kind: 'heading', level: heading[1].length, text: heading[2], id: slug(heading[2]) }); continue; }
    if (l.startsWith('<picture>')) {
      const html = until((x) => x === '</picture>').join('\n'); i++;
      const [, alt, src] = /<img alt="([^"]*)" src="([^"]*)">/.exec(html) ?? [];
      if (!src) throw new Error(`A picture without <img alt="…" src="…">: ${html}`);
      out.push({ kind: 'picture', alt, src, all: [...html.matchAll(/(?:src|srcset)="([^"]*)"/g)].map((m) => m[1]) });
      continue;
    }
    if (l.startsWith('|')) {
      const [head, line, ...rows] = until((x) => !x.startsWith('|')).map((r) => r.trim().replace(/^\||\|$/g, '').split(/(?<!\\)\|/).map((c) => c.trim().replace(/\\\|/g, '|')));
      if (!line?.every((c) => /^:?-+:?$/.test(c)) || rows.some((r) => r.length !== head.length)) throw new Error(`This table is broken: ${l}`);
      out.push({ kind: 'table', head, rows });
      continue;
    }
    const mark = /^(-|\d+\.) /.exec(l)?.[1];
    if (mark) {
      const items = [];
      while (i < lines.length && /^(-|\d+\.) /.test(lines[i])) { const [first, ...more] = [lines[i++], ...until((x) => !/^ {2,}\S/.test(x))]; items.push([first.replace(/^(-|\d+\.) /, ''), ...more.map((x) => x.trim())].join(' ')); while (!lines[i]?.trim() && /^(-|\d+\.) /.test(lines[i + 1] ?? '') && i < lines.length) i++; }
      out.push({ kind: 'list', numbers: mark !== '-', items });
      continue;
    }
    if (/^(<(?!!--)|>|\s|\*\*\*|---)/.test(l)) throw new Error(`This script cannot set the line: ${l}`);
    out.push({ kind: 'text', text: until((x) => !x.trim() || /^(#{1,4} |```|\||<picture>|- )/.test(x)).join(' ') });
  }
  return out;
}

/** Straight quotes are right in a file, but not on a printed page. Code keeps them. */
const curly = (t) => t.replace(/`[^`]*`|\]\([^)]*\)|["']/g, (m, at) => {
  if (m === "'") return '’';
  if (m !== '"') return m;
  return /(^|[\s([])\**$/.test(t.slice(0, at)) ? '“' : '”';
});

/** Long code is broken between its words, never so that a bracket stands alone, and an address after its slashes. */
const long = (t) => t.replace(/([{([]) /g, '$1\u00a0').replace(/ (?=[})\]])/g, '\u00a0').split(' ').map((w) => `<span>${esc(w).replace(/\/(?=[\w&])/g, '/<wbr>')}</span>`).join(' ');

/** Bold, code and links inside of a line. `link` says where a link goes, or nothing if it goes nowhere. */
export function inline(text, link = (x) => x) {
  let out = '';
  let rest = curly(text.replace(/<!--.*?-->/g, ''));
  for (let m; (m = /`([^`]+)`|\[((?:`[^`]*`|[^\]])+)\]\(([^)\s]+)\)|\*\*(.+?)\*\*/.exec(rest)); rest = rest.slice(m.index + m[0].length)) {
    out += esc(rest.slice(0, m.index));
    if (m[1]) out += `<code>${m[1].length < 30 ? `<span>${esc(m[1])}</span>` : long(m[1])}</code>`;
    else if (m[4]) out += `<b>${inline(m[4], link)}</b>`;
    else { const to = link(m[3]); out += to ? `<a href="${esc(to)}">${inline(m[2], link)}</a>` : inline(m[2], link); }
  }
  return out + esc(rest);
}

/** Every line of code is a line of its own, so that long ones can be broken and still be told apart. Comments are softer. */
export function code(text, lang) {
  const comment = { rust: /(^|\s)\/\/ .*$/, bash: /(^|\s)# .*$/ }[lang];
  return `<pre>${text.split('\n').map((l) => { const at = comment ? l.search(comment) : -1; return `<span>${at < 0 ? esc(l) || ' ' : `${esc(l.slice(0, at))}<i>${esc(l.slice(at))}</i>`}</span>`; }).join('')}</pre>`;
}
