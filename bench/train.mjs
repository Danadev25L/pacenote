/**
 * Learns the weights in src/model.js from recorded tasks.
 *
 *   node bench/train.mjs                 learn from the `tune` sites, measure on the `check` sites
 *   node bench/train.mjs --save          learn from both and write src/model.js
 *   node bench/train.mjs --try m.json    write what was learned from `tune` only, for bench/cover.mjs
 *
 * The `final` sites are never opened here.
 *
 * Two facts need more than the recordings. `look` is what the AI said it would need next: it comes from
 * an earlier run of bench/run.mjs. `known` is what was useful on a website before: here, what the
 * recorded people used in the other tasks on the same site. Every step is learned with and without
 * them, because a first visit has neither.
 */
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { availableParallelism } from 'node:os';
import { join } from 'node:path';
import { isMainThread, parentPort, Worker, workerData } from 'node:worker_threads';
import { FACTS, facts, signs } from '../src/rank.js';
import { data, deed, prepared } from './pages.mjs';

const arg = (name, or) => { const i = process.argv.indexOf(`--${name}`); return i < 0 ? or : process.argv[i + 1]; };
const save = process.argv.includes('--save');
const l2 = Number(arg('l2', 3e-3));
const epochs = Number(arg('epochs', 40));
const D = FACTS.length;

/** What the AI said it would need next, by task and step. */
const said = new Map();
for (const f of arg('look', 'tune.notes,v1.notes').split(',')) {
  const file = join(data, 'runs', `${f}.jsonl`);
  if (existsSync(file)) for (const l of readFileSync(file, 'utf8').split('\n')) if (l) { const r = JSON.parse(l); if (r.next) said.set(`${r.task}.${r.step}`, r.next); }
}

const key = (n) => `${n.r}|${n.n || n.guess || ''}`;
/** Turns the steps of one part into numbers. Several threads share the work, website by website. */
function samples(part, slice, slices) {
  const list = prepared(part);
  const sites = [...new Set(list.map((t) => t.site))].sort();
  const all = list.filter((t) => sites.indexOf(t.site) % slices === slice);
  const used = new Map();
  for (const t of all) for (const r of t.steps) if (r) { const n = r.snap.nodes.find((x) => x.k === 'control' && r.right.includes(x.i)); if (n) { const m = used.get(t.site) || new Map(); used.set(t.site, m); const s = m.get(key(n)) || new Set(); s.add(t.task); m.set(key(n), s); } }
  const out = [];
  for (const t of all) {
    const known = {};
    for (const [k, by] of used.get(t.site) || []) if ([...by].some((x) => x !== t.task)) known[k] = 1;
    const history = [];
    let before = null;
    let look = '';
    for (const r of t.steps) {
      if (!r) continue;
      if (r.right.length) {
        const right = new Set(r.right);
        for (const [kind, ask] of [['cold', {}], ['look', { look }], ['warm', { look, known }]]) {
          if (kind === 'look' && !look) continue;
          const { rows } = facts(r.snap, { goal: t.goal, history, before, ...ask });
          const idx = rows.map((x, j) => (right.has(r.snap.nodes[x.at].i) ? j : -1)).filter((j) => j >= 0);
          if (!idx.length) continue;
          const X = new Float32Array(rows.length * D);
          rows.forEach((x, i) => FACTS.forEach((f, k) => { X[i * D + k] = x.f[f] || 0; }));
          out.push({ id: `${t.task}.${r.step}`, kind, n: rows.length, right: idx, X });
        }
      }
      history.push(deed(r));
      before = signs(r.snap);
      look = said.get(`${t.task}.${r.step}`) || '';
    }
  }
  return out;
}

if (!isMainThread) {
  const out = samples(workerData.part, workerData.slice, workerData.slices);
  parentPort.postMessage(out, out.map((r) => r.X.buffer));
  process.exit();
}
const slices = Math.max(1, Math.min(8, Math.floor(availableParallelism() / 2)));
const collect = async (part) => (await Promise.all(Array.from({ length: slices }, (_, slice) => new Promise((ok, no) => { new Worker(new URL(import.meta.url), { workerData: { part, slice, slices } }).once('message', ok).once('error', no); })))).flat().sort((a, b) => (a.id + a.kind < b.id + b.kind ? -1 : 1));

let seed = 7;
const rnd = () => { seed = (seed * 1664525 + 1013904223) >>> 0; return seed / 4294967296; };

/** Which of the controls was the right one? Learned with a softmax over the whole page and Adam. */
function learn(list) {
  const w = new Float64Array(D);
  const g = new Float64Array(D);
  const a = new Float64Array(D);
  const b = new Float64Array(D);
  const order = list.map((_, i) => i);
  let t = 0;
  for (let e = 0; e < epochs; e++) {
    for (let i = order.length - 1; i > 0; i--) { const j = Math.floor(rnd() * (i + 1)); [order[i], order[j]] = [order[j], order[i]]; }
    for (let q = 0; q < order.length; q += 16) {
      g.fill(0);
      const batch = order.slice(q, q + 16);
      for (const at of batch) {
        const r = list[at];
        const s = score(w, r);
        const top = Math.max(...s);
        const p = s.map((x) => Math.exp(x - top));
        const all = p.reduce((x, y) => x + y, 0);
        const good = r.right.reduce((x, i) => x + p[i], 0);
        const isRight = new Set(r.right);
        for (let i = 0; i < r.n; i++) { const d = p[i] / all - (isRight.has(i) ? p[i] / good : 0); if (Math.abs(d) > 1e-7) for (let k = 0; k < D; k++) g[k] += d * r.X[i * D + k]; }
      }
      t++;
      const rate = 0.03 * (1 - (0.8 * e) / epochs);
      for (let k = 0; k < D; k++) { const x = g[k] / batch.length + l2 * w[k]; a[k] = 0.9 * a[k] + 0.1 * x; b[k] = 0.999 * b[k] + 0.001 * x * x; w[k] -= (rate * (a[k] / (1 - 0.9 ** t))) / (Math.sqrt(b[k] / (1 - 0.999 ** t)) + 1e-8); }
    }
  }
  return w;
}
function score(w, r) { const s = new Array(r.n); for (let i = 0; i < r.n; i++) { let z = 0; for (let k = 0; k < D; k++) z += w[k] * r.X[i * D + k]; s[i] = z; } return s; }

const K = [1, 5, 10, 20, 40];
function measure(name, f, list) {
  const hit = K.map(() => 0);
  let loss = 0;
  for (const r of list) {
    const s = f(r);
    const best = Math.max(...r.right.map((i) => s[i]));
    const rank = s.filter((x) => x > best).length;
    K.forEach((k, j) => { if (rank < k) hit[j]++; });
    const top = Math.max(...s);
    loss -= Math.log(r.right.reduce((x, i) => x + Math.exp(s[i] - top), 0) / s.reduce((x, y) => x + Math.exp(y - top), 0) + 1e-12);
  }
  console.log(`${name.padEnd(34)} ${K.map((k, j) => `top${k} ${((100 * hit[j]) / list.length).toFixed(1)}%`).join('  ')}  loss ${(loss / list.length).toFixed(3)}  (${list.length} steps)`);
}

const t0 = Date.now();
const tune = await collect('tune');
const check = await collect('check');
console.log(`${tune.length} samples to learn from, ${check.length} to measure on, ${((Date.now() - t0) / 1000).toFixed(0)} s`);
const F = Object.fromEntries(FACTS.map((k, i) => [k, i]));
const search = (r) => Array.from({ length: r.n }, (_, i) => { const x = (k) => r.X[i * D + F[k]]; return x('nameInGoal') + 0.5 * x('phrase') + x('goalInName') + 0.6 * x('aroundInGoal') + 0.45 * x('hintInGoal') - (x('text') || x('heading') ? 0.5 : 0) - 0.2 * x('disabled'); });
const of = (kind) => check.filter((r) => r.kind === kind);
measure('plain word search', search, of('cold'));
const w = learn(tune);
measure('learned, first visit', (r) => score(w, r), of('cold'));
measure('learned, known from before', (r) => score(w, r), of('warm'));
const some = new Set(of('look').map((r) => r.id));
console.log('Only the steps for which the AI had said what it would need next:');
for (const [name, kind] of [['learned, first visit', 'cold'], ['learned, with these words', 'look'], ['learned, words and known', 'warm']]) measure(name, (r) => score(w, r), of(kind).filter((r) => some.has(r.id)));

const show = (x) => Object.fromEntries(FACTS.map((k, i) => [k, Number(x[i].toFixed(3))]).filter(([k, v]) => Math.abs(v) >= 0.005 && k !== 'bias'));
if (arg('try')) writeFileSync(arg('try'), JSON.stringify({ w: show(w) }));
if (save) {
  const final = learn([...tune, ...check]);
  writeFileSync(new URL('../src/model.js', import.meta.url), `/** Weights of the scorer. Made by bench/train.mjs from recorded tasks (Mind2Web, CC BY 4.0). */\nexport const MODEL = ${JSON.stringify({ w: show(final) }, null, 1).replace(/\n\s+/g, ' ').replace(/"(\w+)":/g, '$1:')};\n`);
  console.log('src/model.js is written, learned from both parts');
} else if (!arg('try')) console.log(Object.entries(show(w)).sort((x, y) => Math.abs(y[1]) - Math.abs(x[1])).map(([k, v]) => `${k} ${v}`).join(', '));
