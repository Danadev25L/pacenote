/**
 * Compares finished runs of bench/run.mjs, step by step on the same steps.
 *
 *   node bench/report.mjs final.notes final.snapshot final.search [--extra 1056] [--model claude-haiku-5-5]
 *
 * The first run is compared with each of the others. The ranges come from drawing whole websites
 * again and again: steps on the same website are alike, so counting single steps would promise too much.
 * --extra: tokens that your way to the AI adds to every call (the `claude` command added 951 on December 30, 2026, and 1,056 a day later).
 * The dollars are the tokens of the table times the price list of the model, no matter how the AI was asked.
 */
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { parseArgs } from 'node:util';
import { price } from '../src/ai.js';
import { data } from './pages.mjs';

const { positionals: names, values: { extra: more, model } } = parseArgs({ allowPositionals: true, options: { extra: { type: 'string', default: '0' }, model: { type: 'string', default: 'claude-haiku-5-5' } } });
const extra = Number(more);
const runs = names.map((name) => ({ name, rows: readFileSync(join(data, 'runs', `${name}.jsonl`), 'utf8').trim().split('\n').map((l) => JSON.parse(l)) }));
const key = (x) => `${x.task} ${x.step}`;
const shared = runs.map((r) => new Map(r.rows.map((x) => [key(x), x])));
const steps = [...shared[0].keys()].filter((k) => shared.every((m) => m.has(k)));
if (!steps.length) throw new Error('These runs have no step in common.');

const pct = (x) => (100 * x).toFixed(1);
const mean = (l) => l.reduce((a, x) => a + x, 0) / l.length;
const mid = (l) => [...l].sort((a, b) => a - b)[l.length >> 1];
console.log(`${steps.length} steps on ${new Set(steps.map((k) => shared[0].get(k).site)).size} websites\n`);
console.log('| run | right | tokens to read, mean | median | tokens written | seconds | $ per 1,000 steps |\n|---|---|---|---|---|---|---|');
runs.forEach(({ name }, r) => {
  const l = steps.map((k) => shared[r].get(k));
  const read = l.map((x) => x.in - extra * x.calls);
  console.log(`| ${name} | ${l.filter((x) => x.ok).length} = ${pct(mean(l.map((x) => (x.ok ? 1 : 0))))} % | ${Math.round(mean(read)).toLocaleString('en')} | ${mid(read).toLocaleString('en')} | ${Math.round(mean(l.map((x) => x.out)))} | ${mean(l.map((x) => x.ms / 1000)).toFixed(1)} | ${(1000 * price(model, { in: mean(read), out: mean(l.map((x) => x.out)) })).toFixed(2)} |`);
});

let seed = 7;
const random = () => { seed = (seed * 1664525 + 1013904223) % 2 ** 32; return seed / 2 ** 32; };
console.log('');
runs.slice(1).forEach(({ name }, r) => {
  const by = new Map();
  for (const k of steps) { const a = shared[0].get(k); const d = Number(Boolean(a.ok)) - Number(Boolean(shared[r + 1].get(k).ok)); by.set(a.site, [...(by.get(a.site) || []), d]); }
  const sites = [...by.values()];
  const all = sites.flat();
  const drawn = Array.from({ length: 5000 }, () => mean(sites.map(() => sites[Math.floor(random() * sites.length)]).flat())).sort((a, b) => a - b);
  console.log(`${names[0]} against ${name}: ${pct(mean(all))} points, 95 % range ${pct(drawn[125])} to ${pct(drawn[4874])}. Only the first is right ${all.filter((d) => d > 0).length} times, only the second ${all.filter((d) => d < 0).length} times. Better on ${sites.filter((s) => mean(s) > 0).length} websites, worse on ${sites.filter((s) => mean(s) < 0).length}, the same on ${sites.filter((s) => mean(s) === 0).length}.`);
});
