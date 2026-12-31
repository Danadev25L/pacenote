/**
 * The example in the picture `notes`: what the small model makes of one real page. The program itself has worked it
 * out, see example.rs. If the model in src/model.rs is another one since then, this stops, so the picture always
 * belongs to the model.
 *
 * page.json is what `Page::index` gave for https://books.toscrape.com on 31 December 2026.
 */
import { facts, read, weights } from './rust.mjs';

const example = JSON.parse(read('docs/make/example.json'));
/** The parts of this page, and how many controls each one has. */
const GROUPS = [['Top bar', 2], ['Side bar with the categories', 51], ['The 20 books', 61]];
/** The control that is explained, and one with a small chance to compare it with. */
const [NAME, LOW] = [example.name, 'A Light in the Attic'];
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
  const { controls } = example;
  if (facts.some((name, i) => (weights[name] ?? 0) !== example.weights[i])) throw new Error('The model has changed. docs/make/example.rs says how to work out docs/make/example.json again');
  if (controls.length !== GROUPS.reduce((sum, [, all]) => sum + all, 0)) throw new Error('docs/make/page.json is another page now: change GROUPS in docs/make/ranking.mjs');

  const best = new Map();
  for (const x of controls) best.set(x.name, Math.max(best.get(x.name) ?? 0, Math.round(1e4 * x.chance) / 100));
  const sorted = [...best].sort((a, b) => b[1] - a[1]);
  const others = sorted.filter(([name]) => name !== NAME && name !== LOW).slice(0, 3);

  // What each fact adds: how true it is, times its weight.
  const adds = facts.map((name, i) => [WORDS[name] ?? [name, ''], example.facts[i] * example.weights[i]]);
  const points = adds.reduce((sum, [, v]) => sum + v, 0);
  const all = adds.filter(([, v]) => Math.abs(v) >= 0.005).sort((a, b) => Math.abs(b[1]) - Math.abs(a[1]));
  const [big, small] = [all.slice(0, 8), all.slice(8)];
  const rest = small.length ? [[[`${COUNT[small.length]} small`, small.length > 1 ? 'facts more' : 'fact more'], points - big.reduce((sum, [, v]) => sum + v, 0)]] : [];
  const parts = [...big.filter(([, v]) => v > 0), ...rest, ...big.filter(([, v]) => v < 0)];
  const values = round(parts.map(([, v]) => v), points);

  return {
    site: 'books.toscrape.com', task: example.task, groups: GROUPS, controls: controls.length, kept: example.seen,
    tokens: example.tokens, notes: example.notes, text: [...example.text.split('\n'), `Not shown: ${example.left}`],
    order: controls.map((x) => x.shown),
    chances: sorted.filter((x) => x[0] === NAME || x[0] === LOW || others.includes(x)),
    why: { name: NAME, points: Math.round(points * 100) / 100, facts: parts.map(([words], i) => [...words, values[i]]) },
  };
}
