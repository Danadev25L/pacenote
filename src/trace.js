/**
 * The replay: one HTML file that shows what the AI saw, what it answered and what happened.
 *
 * A run is drawn as a rally stage. The road is straight where the way was known by heart,
 * bends where the AI had to think, and makes a hairpin where something did not work.
 *
 * Everything in a trace comes from strangers' websites, so nothing of it is ever put into
 * the page as HTML, and the page is not allowed to load anything.
 */
const STYLE = `
:root { color-scheme: light dark; --ground: #dfe5e8; --ink: #11171b; --soft: #55626b; --road: #39434b; --line: #dfe5e8; --edge: #b4c0c7; --pad: #f7f9fa; --mark: #ffe04a; --bad: #b32600; --good: #0b6b3a; }
@media (prefers-color-scheme: dark) { :root { --ground: #0e1418; --ink: #e3e9ed; --soft: #92a0aa; --road: #66737d; --line: #0e1418; --edge: #2b363e; --pad: #151d22; --mark: #6b5700; --bad: #ff8a66; --good: #6fd39b; } }
* { box-sizing: border-box; }
body { margin: 0; background: var(--ground); color: var(--ink); font: 15px/1.45 "Helvetica Neue", "Segoe UI", Roboto, sans-serif; }
h1, h2, .n, .big { font-family: "Avenir Next Condensed", "DIN Condensed", Bahnschrift, "Roboto Condensed", "Arial Narrow", sans-serif; font-weight: 700; }
header { padding: 28px clamp(16px, 4vw, 56px) 20px; }
h1 { font-size: clamp(26px, 4vw, 46px); line-height: 1.04; margin: 0 0 10px; max-width: 26ch; text-wrap: balance; overflow-wrap: anywhere; }
.big { font-size: clamp(18px, 2.2vw, 24px); line-height: 1.2; margin: 0 0 10px; max-width: 60ch; white-space: pre-wrap; overflow-wrap: anywhere; }
.big b { margin-right: .4em; }
.ok { color: var(--good); } .no { color: var(--bad); }
.facts { color: var(--soft); margin: 0; }
main { display: grid; grid-template-columns: minmax(320px, 5fr) minmax(0, 6fr); gap: 0 32px; padding: 0 clamp(16px, 4vw, 56px) 60px; align-items: start; }
#stage { position: relative; padding-left: 92px; }
#stage svg { position: absolute; left: 0; top: 0; width: 92px; height: 100%; overflow: visible; }
ol { list-style: none; margin: 0; padding: 0; }
.step { display: block; width: 100%; text-align: left; font: inherit; color: inherit; background: none; border: 0; border-radius: 6px; padding: 12px 14px; margin: 0 0 6px; cursor: pointer; }
.step:hover { background: color-mix(in srgb, var(--pad) 55%, transparent); }
.step[aria-current=true] { background: var(--pad); }
.step:focus-visible, .run:focus-visible { outline: 3px solid var(--ink); outline-offset: 1px; }
.n { font-size: 21px; line-height: 1.1; display: block; overflow-wrap: anywhere; }
.at { color: var(--soft); font-size: 13px; }
.did { display: block; margin-top: 4px; overflow-wrap: anywhere; }
.did.bad { color: var(--bad); font-weight: 600; }
#pad { position: sticky; top: 16px; background: var(--pad); border-radius: 6px; padding: 18px 20px 22px; max-height: calc(100vh - 32px); overflow: auto; }
#pad h2 { font-size: 21px; margin: 0 0 2px; line-height: 1.15; }
#pad p { margin: 0 0 12px; color: var(--soft); font-size: 13px; overflow-wrap: anywhere; }
pre { margin: 0 0 18px; font: 12.5px/1.55 ui-monospace, "SF Mono", Consolas, monospace; white-space: pre-wrap; overflow-wrap: anywhere; }
pre.said { border-left: 4px solid var(--road); padding-left: 12px; }
mark { background: var(--mark); color: inherit; padding: 1px 0; }
.runs { width: 100%; border-collapse: collapse; margin: 0 0 28px; } .runs td { padding: 6px 12px 6px 0; border-top: 1px solid var(--edge); vertical-align: top; } .runs td:not(:nth-child(2)) { white-space: nowrap; } .runs td:nth-child(n+3) { color: var(--soft); }
.run { font: inherit; color: inherit; background: none; border: 0; padding: 0; text-align: left; cursor: pointer; text-decoration: underline; text-underline-offset: 3px; }
.run[aria-current=true] { font-weight: 700; text-decoration-thickness: 3px; }
@media (max-width: 860px) { main { display: block; } #pad { position: static; max-height: none; margin: 4px 0 18px; } #stage { padding-left: 56px; } #stage svg { width: 56px; } }
@media print { #pad { position: static; max-height: none; } }
`;

/* c8 ignore start: this function runs in the report, not here */
function app() {
  const runs = JSON.parse(document.getElementById('runs').textContent);
  const el = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text !== undefined) e.textContent = text; return e; };
  const $ = (id) => document.getElementById(id);
  const secs = (ms) => (ms < 950 ? `${Math.round(ms)} ms` : `${(ms / 1000).toFixed(ms < 9950 ? 1 : 0)} s`);
  const num = (n) => Math.round(n).toLocaleString('en-US');
  const money = (c) => (c ? `$${c < 0.01 ? c.toFixed(4) : c.toFixed(2)}` : '');
  const few = (n, one, many) => `${num(n)} ${n === 1 ? one : many}`;
  let run = 0;
  let at = 0;

  const trouble = (s) => (s.did.some((d) => !d.ok) ? 2 : s.did.some((d) => d.idle) ? 1 : 0);

  function facts(r) {
    return [secs(r.ms || 0), few(r.spent.calls, 'AI call', 'AI calls'), r.spent.in ? `${num(r.spent.in + r.spent.out)} tokens` : '', money(r.spent.cost), { lightpanda: 'Lightpanda', chrome: 'Chrome' }[r.browser] || r.browser, (r.began || '').slice(0, 16).replace('T', ' ')].filter(Boolean).join(' · ');
  }

  function head() {
    const r = runs[run];
    const res = r.result || {};
    $('task').textContent = r.goal;
    const line = $('answer');
    line.replaceChildren(el('b', res.ok ? 'ok' : 'no', res.ok ? '✓ Done.' : '✕ Not done.'));
    line.append(res.ok ? (/^done\.?$/i.test(res.answer || '') ? '' : res.answer || '') : res.why || '');
    $('facts').textContent = facts(r);
    const more = [...(r.asked || []).map((q) => `A person was asked about: ${q.what} (${q.why}). The answer was ${q.yes ? 'yes' : 'no'}.`), ...(r.flagged || []).map((t) => `Text on a page tried to give orders and was marked: “${t.slice(0, 160)}”`)];
    $('guard').replaceChildren(...more.map((t) => el('p', 'facts', t)));
  }

  function list() {
    const r = runs[run];
    $('steps').replaceChildren(...r.steps.map((s, i) => {
      const li = el('li');
      const b = el('button', 'step');
      b.type = 'button';
      b.append(el('span', 'n', s.kind === 'check' ? 'A second look' : s.title || s.url));
      const next = r.steps[i + 1]?.at ?? r.ms;
      b.append(el('span', 'at', [`at ${secs(s.at)}`, s.kind === 'known' ? 'known by heart, no AI' : s.model, s.in ? `${num(s.in)} tokens` : '', s.kind === 'known' && next ? secs(next - s.at) : s.ms ? secs(s.ms) : ''].filter(Boolean).join(' · ')));
      for (const d of s.did) b.append(el('span', `did${d.ok ? '' : ' bad'}`, `${d.ok ? (d.idle ? '! ' : '') : '!! '}${d.say}`));
      if (!s.did.length && s.said) b.append(el('span', 'did', s.said.split('\n').filter((l) => !/^next:/i.test(l)).join('\n').slice(0, 300)));
      b.onclick = () => pick(i);
      li.append(b);
      return li;
    }));
    requestAnimationFrame(road);
  }

  /** The road goes past every step. How hard it bends says how the step went. */
  function road() {
    const r = runs[run];
    const svg = $('road');
    const boxes = [...document.querySelectorAll('.step')].map((b) => b.parentElement.offsetTop + 24);
    const wide = svg.clientWidth || 92;
    const mid = wide / 2 - 4;
    let d = `M ${mid} -8`;
    let y0 = -8;
    let x0 = mid;
    r.steps.forEach((s, i) => {
      const y = boxes[i];
      const t = trouble(s);
      const side = i % 2 ? 1 : -1;
      const x = s.kind === 'known' && !t ? mid : mid + side * (t === 2 ? wide * 0.34 : t ? wide * 0.22 : wide * 0.1);
      if (t === 2) {
        // A hairpin: out to one side, back past the middle, and out again.
        const h = Math.max(20, (y - y0) / 2);
        d += ` C ${x0} ${y0 + h}, ${mid - side * wide * 0.5} ${y - 26}, ${mid} ${y - 16} S ${x + side * 14} ${y - 14}, ${x} ${y}`;
      } else d += ` C ${x0} ${y0 + (y - y0) * 0.5}, ${x} ${y0 + (y - y0) * 0.5}, ${x} ${y}`;
      x0 = x;
      y0 = y;
    });
    const last = $('steps').offsetHeight - 6;
    d += ` C ${x0} ${y0 + 20}, ${mid} ${Math.max(y0 + 20, last - 20)}, ${mid} ${Math.max(last, y0 + 30)}`;
    const ns = 'http://www.w3.org/2000/svg';
    const shape = (tag, a) => { const e = document.createElementNS(ns, tag); for (const k in a) e.setAttribute(k, a[k]); return e; };
    const here = boxes[at];
    svg.replaceChildren(shape('path', { d, fill: 'none', stroke: 'var(--road)', 'stroke-width': 15, 'stroke-linecap': 'butt', 'stroke-linejoin': 'round' }), shape('path', { d, fill: 'none', stroke: 'var(--line)', 'stroke-width': 1.5, 'stroke-dasharray': '9 8' }));
    const path = svg.firstChild;
    // Where on the road is the chosen step?
    if (here !== undefined) {
      let [a, b] = [0, path.getTotalLength()];
      for (let k = 0; k < 22; k++) { const m = (a + b) / 2; if (path.getPointAtLength(m).y < here) a = m; else b = m; }
      const p = path.getPointAtLength(a);
      svg.append(shape('circle', { cx: p.x, cy: p.y, r: 11, fill: 'var(--mark)', stroke: 'var(--ink)', 'stroke-width': 2.5 }));
    }
  }

  function pad() {
    const s = runs[run].steps[at];
    const box = $('pad');
    if (!s) { box.replaceChildren(el('p', '', 'Nothing was done in this run.')); return; }
    const parts = [el('h2', '', s.kind === 'check' ? 'What the check says' : s.view ? 'What the AI saw' : 'No AI needed')];
    parts.push(el('p', '', [s.url, s.view ? (s.whole ? 'the whole page' : s.of ? `${num(s.shown)} of ${num(s.of)} controls` : 'the part that matters') : ''].filter(Boolean).join(' · ')));
    if (s.view) {
      const pre = el('pre');
      const used = new Set(s.did.map((d) => d.i).filter(Boolean));
      // Mark the controls that were used, from their number to the end of their name.
      for (const piece of s.view.split(/(?=\[\d+\])|(?<= · )|(?<=\n)/)) {
        const m = /^\[(\d+)\]/.exec(piece);
        if (m && used.has(Number(m[1]))) { const [, text, rest] = /^([\s\S]*?)(\s*(?: · |\n)?\s*)$/.exec(piece); pre.append(el('mark', '', text), rest); } else pre.append(piece);
      }
      parts.push(pre);
      if (s.left) parts.push(el('p', '', `Not shown: ${s.left}`));
    }
    if (s.extra) parts.push(el('h2', '', 'It was also told'), el('pre', '', s.extra));
    if (s.said) { if (s.kind !== 'check') parts.push(el('h2', '', 'What it answered')); parts.push(el('pre', 'said', s.said)); }
    if (!s.view && s.did.length && !s.said) parts.push(el('p', '', 'This step was repeated from memory. The control was found again by its name and its place on the page.'));
    box.replaceChildren(...parts);
    box.scrollTop = 0;
    document.querySelectorAll('.step').forEach((b, i) => b.setAttribute('aria-current', String(i === at)));
    if (matchMedia('(max-width: 860px)').matches) document.querySelectorAll('.step')[at]?.parentElement.append(box); else if (box.parentElement !== $('main')) $('main').append(box);
  }

  function pick(i, { focus = false } = {}) {
    const n = runs[run].steps.length;
    at = Math.max(0, Math.min(n - 1, i));
    pad();
    road();
    if (focus) { const b = document.querySelectorAll('.step')[at]; b?.focus({ preventScroll: true }); b?.scrollIntoView({ block: 'nearest' }); }
  }

  function open(i) {
    run = i;
    at = 0;
    document.querySelectorAll('.run').forEach((b, k) => b.setAttribute('aria-current', String(k === i)));
    head();
    list();
    // Begin where it went wrong, if it did.
    const bad = runs[run].result?.ok ? -1 : runs[run].steps.findLastIndex((s) => trouble(s) === 2);
    pick(bad >= 0 ? bad : 0);
  }

  if (runs.length > 1) {
    const table = el('table', 'runs');
    runs.forEach((r, i) => {
      const row = table.insertRow();
      row.append(el('td', r.result?.ok ? 'ok' : 'no', r.result?.ok ? '✓ done' : '✕ not done'));
      const cell = row.insertCell();
      const b = el('button', 'run', r.label || r.goal);
      b.type = 'button';
      b.onclick = () => { open(i); $('task').scrollIntoView({ block: 'start', behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' }); };
      cell.append(b);
      for (const t of [secs(r.ms || 0), few(r.spent.calls, 'AI call', 'AI calls'), `${num(r.spent.in + r.spent.out)} tokens`, money(r.spent.cost)]) row.append(el('td', '', t));
    });
    $('all').append(table);
  }
  addEventListener('keydown', (e) => { const step = { ArrowDown: 1, j: 1, ArrowUp: -1, k: -1 }[e.key]; if (step && !e.metaKey && !e.ctrlKey && !e.altKey) { e.preventDefault(); pick(at + step, { focus: true }); } });
  new ResizeObserver(() => road()).observe($('stage'));
  open(0);
}
/* c8 ignore stop */

/**
 * @param {object|object[]} trace the `trace` of a result, or several of them
 * @param {{title?: string}} [o]
 * @returns {string} a complete HTML page
 */
export function report(trace, { title } = {}) {
  const runs = Array.isArray(trace) ? trace : [trace];
  const safe = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);
  const data = JSON.stringify(runs).replace(/</g, '\\u003c').replace(/\u2028|\u2029/g, ' ');
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<title>${safe(title || (runs.length === 1 ? runs[0].goal : `${runs.length} runs`)).slice(0, 120)} – Pacenote</title>
<style>${STYLE}</style>
</head>
<body>
<header>
<div id="all"></div>
<h1 id="task"></h1>
<p class="big" id="answer"></p>
<p class="facts" id="facts"></p>
<div id="guard"></div>
</header>
<main id="main">
<div id="stage"><svg id="road" aria-hidden="true"></svg><ol id="steps" aria-label="Steps"></ol></div>
<section id="pad" aria-live="polite" aria-label="Details of the chosen step" tabindex="0"></section>
</main>
<script type="application/json" id="runs">${data}</script>
<script>(${app})()</script>
</body>
</html>
`;
}
