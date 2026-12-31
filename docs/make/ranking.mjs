/**
 * The example in the picture `notes`: what the small model makes of one real page. It is worked out every time,
 * so the picture always belongs to the model in src/model.js.
 *
 * page.json is what `page.index()` gave for https://books.toscrape.com on 31 December 2026.
 */
import { readFileSync } from 'node:fs';
import { notes } from '../../src/index.js';
import { MODEL } from '../../src/model.js';
import { facts, score } from '../../src/rank.js';

const snap = JSON.parse(readFileSync(new URL('page.json', import.meta.url), 'utf8'));
const task = 'What is the cheapest travel book, and what does it cost?';
/** The parts of this page, and how many controls each one has. */
const GROUPS = [['Top bar', 2], ['Side bar with the categories', 51], ['The 20 books', 61]];
/** The control that is explained, and one with a small chance to compare it with. */
const [NAME, LOW] = ['Travel', 'A Light in the Attic'];
/** What the facts about this control mean, in two short lines. */
const WORDS = {
  nameInGoal: ['its name is', 'in the task'], aroundInGoal: ['words near it', 'are in it too'], goalInName: ['it covers a part', 'of the task'], hintInGoal: ['its address has', 'words of the task'],
  firstScreen: ['it is on the', 'first screen'], order: ['its place', 'on the page'], short: ['its name', 'is short'], link: ['it is', 'a link'], inItem: ['it stands', 'in a list'], aside: ['it stands in', 'the side bar'], crowd: ['it has many', 'neighbors'],
};
const COUNT = ['no', 'one', 'two', 'three', 'four', 'five', 'six', 'seven', 'eight'];

/** Two digits each, in such a way that they still add up to the sum: those that were rounded the farthest give way. */
function round(parts, sum) {
  const out = parts.map((v) => Math.round(v * 100));
  for (let off = out.reduce((a, b) => a + b, 0) - Math.round(sum * 100); off; off -= Math.sign(off)) {
    const far = out.map((v, i) => (v - parts[i] * 100) * Math.sign(off));
    out[far.indexOf(Math.max(...far))] -= Math.sign(off);
  }
  return out.map((v) => v / 100);
}

export function ranking() {
  const short = notes(snap, { goal: task });
  const controls = snap.nodes.filter((x) => x.k === 'control');
  if (controls.length !== GROUPS.reduce((sum, [, all]) => sum + all, 0)) throw new Error('docs/make/page.json is another page now: change GROUPS in docs/make/ranking.mjs');
  const kept = new Set(short.shown);

  const best = new Map();
  for (const x of controls) best.set(x.n, Math.max(best.get(x.n) ?? 0, Math.round(1e4 * short.chance.get(x.i)) / 100));
  const sorted = [...best].sort((a, b) => b[1] - a[1]);
  const others = sorted.filter(([name]) => name !== NAME && name !== LOW).slice(0, 3);

  const { f } = facts(snap, { goal: task }).rows.find((r) => snap.nodes[r.at].k === 'control' && snap.nodes[r.at].n === NAME);
  const points = score(f, MODEL);
  const all = Object.entries(f).map(([k, v]) => [WORDS[k] ?? [k, ''], v * (MODEL.w[k] || 0)]).filter(([, v]) => Math.abs(v) >= 0.005).sort((a, b) => Math.abs(b[1]) - Math.abs(a[1]));
  const [big, small] = [all.slice(0, 8), all.slice(8)];
  const rest = small.length ? [[[`${COUNT[small.length]} small`, small.length > 1 ? 'facts more' : 'fact more'], points - big.reduce((sum, [, v]) => sum + v, 0)]] : [];
  const parts = [...big.filter(([, v]) => v > 0), ...rest, ...big.filter(([, v]) => v < 0)];
  const values = round(parts.map(([, v]) => v), points);

  return {
    site: 'books.toscrape.com', task, groups: GROUPS, controls: controls.length, kept: short.seen,
    tokens: notes(snap, { goal: task, budget: 1e6 }).tokens, notes: short.tokens, text: [...short.text.split('\n'), `Not shown: ${short.left}`],
    order: controls.map((x) => kept.has(x.i)),
    chances: sorted.filter((x) => x[0] === NAME || x[0] === LOW || others.includes(x)),
    why: { name: NAME, points: Math.round(points * 100) / 100, facts: parts.map(([words], i) => [...words, values[i]]) },
  };
}
