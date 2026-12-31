/**
 * Brings the recorded pages of Mind2Web back to life, so any browser can open them.
 * The recordings hold the HTML, the box of every element and whether it reacts to clicks.
 */
import { createServer } from 'node:http';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const here = dirname(fileURLToPath(import.meta.url));
export const data = process.env.PACENOTE_BENCH_DATA || join(here, 'data');

export function tasks(only = () => true) {
  const dir = join(data, 'tasks');
  if (!existsSync(dir)) throw new Error('No benchmark data yet. Run: node bench/get.mjs');
  return readdirSync(dir).filter((f) => f.endsWith('.json')).sort().filter(only).map((f) => JSON.parse(readFileSync(join(dir, f), 'utf8')));
}

/** These websites were kept away until everything was finished. The final numbers come only from them. */
export const FINAL = new Set(('agoda amazon amtrak apple boardgamegeek booking cabelas cargurus carmax carnival flightaware foxsports gamestop marriott menards '
  + 'new.mta.info nps.gov parking soundcloud store.steampowered ultimate-guitar us.megabus viator yellowpages').split(' '));

/** Websites, not steps, are split: `tune` to learn from, `check` to compare ideas, `final` for the exam. */
export function split(sites) {
  const all = [...new Set(sites)].sort();
  const mine = all.filter((s) => !FINAL.has(s));
  return { tune: mine.filter((_, i) => i % 2 === 0), check: mine.filter((_, i) => i % 2 === 1), final: all.filter((s) => FINAL.has(s)) };
}

/** All prepared steps, grouped by task: `[{task, site, goal, steps: [...]}]`. */
export function prepared(part) {
  const dir = join(data, 'read');
  if (!existsSync(dir)) throw new Error('No prepared pages yet. Run: node bench/get.mjs, then node bench/prepare.mjs');
  const by = new Map();
  for (const f of readdirSync(dir)) { const r = JSON.parse(readFileSync(join(dir, f), 'utf8')); if (!by.has(r.task)) by.set(r.task, []); by.get(r.task)[r.step] = r; }
  const list = [...by].sort((a, b) => (a[0] < b[0] ? -1 : 1)).map(([task, steps]) => ({ task, steps, site: steps.find(Boolean).site, goal: steps.find(Boolean).goal }));
  if (!part) return list;
  const sites = new Set(split(list.map((t) => t.site))[part]);
  return list.filter((t) => sites.has(t.site));
}

/** What the person did in one recorded step, in the form Pacenote keeps its own history. */
export function deed(r) {
  const right = new Set(r.right);
  const n = r.snap?.nodes.find((x) => right.has(x.i) && x.k === 'control') || r.snap?.nodes.find((x) => right.has(x.i));
  const text = r.did[r.step] || '';
  const act = /-> (\w+)(?:: ([\s\S]*))?$/.exec(text);
  const el = /^\[([^\]]*)\]\s*([\s\S]*?) ->/.exec(text);
  return { role: n?.r || el?.[1], name: n ? n.n || n.t || n.guess || '' : el?.[2] || '', kind: act?.[1], value: act?.[2], say: { TYPE: `typed "${act?.[2]}" into`, SELECT: `chose "${act?.[2]}" in`, ENTER: 'pressed Enter in', HOVER: 'pointed at' }[act?.[1]] || 'clicked', on: el?.[2] || el?.[1] || '' };
}

const VOID = new Set(['area', 'br', 'col', 'embed', 'hr', 'img', 'input', 'link', 'meta', 'source', 'track', 'wbr']);

/** Removes everything that would load or run something, and closes tags the way browsers expect. */
export function clean(html) {
  return html.replace(/<!DOCTYPE[^>]*>/i, '<!doctype html>')
    .replace(/<([a-zA-Z][\w:.-]*)((?:\s+[^\s=>/]+(?:="[^"]*")?)*)\s*\/>/g, (_, tag, attrs) => (VOID.has(tag.toLowerCase()) ? `<${tag}${attrs}>` : `<${tag}${attrs}></${tag}>`))
    // Mind2Web stores the live state of fields under names of its own.
    .replace(/\saria_label="/g, ' aria-label="').replace(/\saria_role="/g, ' role="').replace(/\soption_selected="true"/g, ' selected=""')
    .replace(/<input\b[^>]*>/gi, (m) => { const v = /\sinput_value="([^"]*)"/.exec(m); const box = /\stype="(checkbox|radio)"/i.test(m); return m.replace(/\sinput_checked="true"/, ' checked=""').replace(v && !box ? /\svalue="[^"]*"/g : /$^/, '').replace(/\sinput_value="([^"]*)"/, v && !box ? ' value="$1"' : ''); })
    .replace(/<(script|style|noscript)\b[\s\S]*?<\/\1\s*>/gi, '').replace(/<(link|meta|base)\b[^>]*>/gi, '')
    // The recording holds the inside of a frame as its children, which only a div can show.
    .replace(/<(\/?)(?:iframe|frame|object)\b/gi, '<$1div').replace(/(<(?:embed|video|audio|source)\b[^>]*?)\s(?:src|data|srcset)="[^"]*"/gi, '$1')
    .replace(/\s(?:style|onload|onerror|onclick|onsubmit|onchange|onfocus|onblur|autofocus|srcset)="[^"]*"/gi, '');
}

/** Runs in the page: gives every element its recorded box, visibility and clickability. */
export function revive(real) {
  const box = (e) => { const a = e.getAttribute?.('bounding_box_rect'); if (!a) return null; const [x, y, w, h] = a.split(',').map(Number); return { x, y, width: w, height: h, left: x, top: y, right: x + w, bottom: y + h }; };
  const gone = (b) => !b || (b.x === -1 && b.y === -1 && b.width === -1 && b.height === -1);
  if (!real) Element.prototype.getBoundingClientRect = function rect() { const b = box(this); return b && !gone(b) ? b : { x: 0, y: 0, width: 0, height: 0, left: 0, top: 0, right: 0, bottom: 0 }; };
  const go = () => {
    const walk = (e, up) => {
      const b = box(e);
      const has = !gone(b);
      let any = has;
      for (const c of e.children) if (walk(c, has ? b : up)) any = true;
      if (/^(option|optgroup|html|body|head|title)$/.test(e.localName)) return any;
      if (!any) e.style.display = 'none';
      else if (real) {
        if (has) e.style.cssText = `position:absolute;box-sizing:border-box;margin:0;left:${b.x - (up?.x ?? 0)}px;top:${b.y - (up?.y ?? 0)}px;width:${b.width}px;height:${b.height}px;${e.localName === 'text' ? 'white-space:nowrap' : 'padding:0'}`;
        else e.style.display = 'contents';
      }
      if (e.getAttribute('is_clickable') === 'true') { if (real) e.style.cursor = 'pointer'; else e.onclick = () => {}; }
      return any;
    };
    if (document.body) walk(document.body, { x: 0, y: 0 });
  };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', go); else go();
}

/**
 * Runs in the page. Would a click on this element do the same as a click on the marked one?
 * True when both belong to the same button, link or field.
 */
export function sameTarget(chosen, ids) {
  const ACT = 'a,button,input,select,textarea,summary,option,label,[role=button],[role=link],[role=tab],[role=menuitem],[role=option],[role=checkbox],[role=radio],[role=switch],[role=combobox],[role=textbox],[role=searchbox],[role=gridcell],[contenteditable],[is_clickable=true]';
  const field = (e) => (e?.localName === 'label' && e.control) || e;
  const act = (e) => field(e?.closest?.(ACT) || e);
  for (const id of ids) {
    const pos = document.querySelector(`[backend_node_id="${id}"]`);
    if (!pos || !chosen) continue;
    if (chosen === pos || act(chosen) === act(pos)) return true;
    const sel = pos.localName === 'option' ? pos.closest('select') : null;
    if (sel && act(chosen) === sel) return true;
    if (pos.contains(chosen)) { const inner = [...pos.querySelectorAll(ACT)].map(act); if (new Set(inner).size <= 1) return true; }
    if (chosen.contains(pos)) { const inner = [...chosen.querySelectorAll(ACT)].map(act); if (new Set([...inner, act(pos)]).size <= 1) return true; }
  }
  return false;
}

/** Serves every recorded step at /<task>/<step>. */
export async function serve(all) {
  const byId = new Map(all.map((t) => [t.id, t]));
  const server = createServer((q, r) => {
    const [, id, step] = q.url.split('/');
    const a = byId.get(id)?.actions[Number(step)];
    r.setHeader('content-type', 'text/html; charset=utf-8');
    if (!a) { r.statusCode = 404; r.end(''); return; }
    r.end(clean(a.html));
  });
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  return { url: `http://127.0.0.1:${server.address().port}`, close: () => server.close() };
}

/** Runs `job` over the list with a few workers at once. */
export async function pool(list, workers, job) {
  const out = new Array(list.length);
  let next = 0;
  await Promise.all(Array.from({ length: workers }, async (_, w) => { while (next < list.length) { const i = next++; out[i] = await job(list[i], i, w); } }));
  return out;
}
