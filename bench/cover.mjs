/**
 * How often is the control that a person used next inside the notes? No AI needed.
 *
 *   node bench/cover.mjs [--part check] [--budgets 1000,1400] [--model m.json] [--with look,known]
 */
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { notes } from '../src/notes.js';
import { signs } from '../src/rank.js';
import { data, deed, prepared } from './pages.mjs';

const arg = (name, or) => { const i = process.argv.indexOf(`--${name}`); return i < 0 ? or : process.argv[i + 1]; };
const budgets = arg('budgets', '1000,1400').split(',').map(Number);
const model = arg('model') ? JSON.parse(readFileSync(arg('model'), 'utf8')) : undefined;
const extra = arg('with', '');
const part = arg('part', 'check');
const said = new Map();
for (const f of ['tune.notes', 'v1.notes']) { const file = join(data, 'runs', `${f}.jsonl`); if (existsSync(file)) for (const l of readFileSync(file, 'utf8').split('\n')) if (l) { const r = JSON.parse(l); if (r.next) said.set(`${r.task}.${r.step}`, r.next); } }

const res = budgets.map(() => ({ n: 0, hit: 0, tokens: [], whole: 0, ms: 0 }));
const all = prepared(part);
for (const t of all) {
  const known = {};
  if (extra.includes('known')) for (const o of all) if (o.site === t.site && o !== t) for (const r of o.steps) { const n = r?.snap.nodes.find((x) => x.k === 'control' && r.right.includes(x.i)); if (n) known[`${n.r}|${n.n || n.guess || ''}`] = 1; }
  const history = [];
  let before = null;
  let look = '';
  for (const r of t.steps) {
    if (!r) continue;
    if (r.right.length) budgets.forEach((budget, k) => {
      const t0 = performance.now();
      const v = notes(r.snap, { goal: t.goal, history, before, budget, model, known, ...(extra.includes('look') ? { look } : {}) });
      const R = res[k];
      R.ms += performance.now() - t0;
      R.n++;
      if (r.right.some((i) => v.shown.includes(i))) R.hit++;
      R.tokens.push(v.tokens);
      if (v.whole) R.whole++;
    });
    history.push(deed(r));
    before = signs(r.snap);
    look = said.get(`${t.task}.${r.step}`) || '';
  }
}
budgets.forEach((b, k) => { const R = res[k]; R.tokens.sort((x, y) => x - y); console.log(`budget ${b}: right control in the notes ${((100 * R.hit) / R.n).toFixed(1)}% of ${R.n}, tokens median ${R.tokens[R.n >> 1]} mean ${(R.tokens.reduce((x, y) => x + y) / R.n).toFixed(0)}, whole page shown ${R.whole}, ${(R.ms / R.n).toFixed(1)} ms per page`); });
