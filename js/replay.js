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
