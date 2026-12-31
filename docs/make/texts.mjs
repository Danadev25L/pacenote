/** Puts the measured numbers into the texts, and finds what no longer fits: broken links, and things in the code that no text names. */
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import * as offers from '../../src/index.js';
import { price } from '../../src/ai.js';
import { MODEL } from '../../src/model.js';
import { blocks } from './markdown.mjs';

const ROOT = new URL('../../', import.meta.url);
const read = (p) => readFileSync(new URL(p, ROOT), 'utf8');
export const TEXTS = ['docs/architecture.md', 'docs/decisions.md', 'docs/api.md', 'SECURITY.md', 'CONTRIBUTING.md', 'CHANGELOG.md'];

const show = (x) => (typeof x === 'number' && Number.isInteger(x) && x >= 1000 ? x.toLocaleString('en-US') : String(x));
const signed = (x, digits) => `${x < 0 ? '−' : '+'}${Math.abs(x).toFixed(digits)}`;

/** Of the two ways to show the full page, the one with more right answers counts. */
export const better = (exam) => (exam.quote.right >= exam.page.right ? 'quote' : 'page');

/** What a million tokens cost, read and written, as the program counts it. */
const cost = (model) => { const [read, written] = [{ in: 1e6, out: 0 }, { in: 0, out: 1e6 }].map((a) => price(model, a)); if (!read) throw new Error(`src/ai.js has no price for ${model}`); return { in: read, out: written }; };

/** What can stand in a marker `<!--=…-->` of a text. */
const words = (n) => ({
  ...n, lightpanda: offers.LIGHTPANDA_VERSION, weights: Object.keys(MODEL.w).length, small: cost('claude-haiku-5-5'), strong: cost('claude-opus-5-6'),
  best: n.exam[better(n.exam)], against: n.exam.against[better(n.exam)],
  weight: (name) => { if (!(name in MODEL.w)) throw new Error(`The model has no weight "${name}"`); return signed(MODEL.w[name], 2); },
  pct: (a, b) => ((100 * a) / b).toFixed(1), times: (a, b) => Math.round(a / b), usd: (x, digits = 2) => x.toFixed(digits), seconds: (ms) => (ms / 1000).toFixed(1),
  span: ([a, b]) => `${show(a)} to ${show(b)}`,
  range: ([mean, from, to]) => `${signed(mean, 1)} points, 95 % range ${from < 0 ? '−' : ''}${Math.abs(from).toFixed(1)} to ${to < 0 ? '−' : ''}${Math.abs(to).toFixed(1)}`,
});

/** @returns {string[]} the files that have changed */
export function refresh(n) {
  const all = words(n);
  const value = (what) => { const v = new Function(...Object.keys(all), `return (${what})`)(...Object.values(all)); if (v === undefined || Number.isNaN(v)) throw new Error(`docs/numbers.json has nothing for ${what}`); return show(v); };
  return TEXTS.filter((file) => {
    const was = read(file);
    const is = was.replace(/<!--=(.+?)-->.*?<!--\/-->/g, (_, what) => `<!--=${what}-->${value(what)}<!--/-->`);
    if (is !== was) writeFileSync(new URL(file, ROOT), is);
    return is !== was;
  });
}

/** Sentences that are only true as long as the numbers say so. @returns {string[]} those that somebody has to read again */
export function doubts(n) {
  const { exam: e, live, mcp } = n;
  const [, from, to] = e.against[better(e)];
  const half = (100 * e.notes.right) / e.steps;
  return [
    [from <= 0 && to >= 0, 'docs/decisions.md, 1: "The difference in right answers is too small to mean anything", "as often right"'],
    [half > 40 && half < 60, 'docs/decisions.md, top: "so about half is a normal result"'],
    [e.search.right < e.notes.right && e.search.seconds > e.notes.seconds, 'docs/decisions.md, 2: search is less often right and takes longer'],
    [live.second.seconds < live.first.seconds && live.second.calls < live.first.calls, 'docs/decisions.md, 4: the second time is faster'],
    [mcp.second.tokens < mcp.first.tokens && mcp.first.tokens < mcp.playwright.tokens, 'docs/decisions.md, 6: Pacenote sends less than the other server'],
  ].filter(([ok]) => !ok).map(([, what]) => what);
}

/** @returns {string[]} everything that is wrong */
export function problems() {
  const wrong = [];
  const pages = new Map();
  const page = (file) => { if (!pages.has(file)) pages.set(file, file.endsWith('README.md') ? headings(file) : blocks(read(file)).filter((b) => b.kind === 'heading').map((b) => b.id)); return pages.get(file); };
  // Those files are not made here and may hold things that the small converter does not know.
  const headings = (file) => blocks(read(file).split('\n').filter((l) => /^#{1,4} /.test(l)).join('\n')).map((b) => b.id);
  for (const file of TEXTS) {
    const text = read(file);
    if (/\$\d/.test(text.replace(/<!--=.+?-->.*?<!--\/-->/g, ''))) wrong.push(`${file}: an amount in dollars is typed by hand. Take it from docs/numbers.json or src/ai.js`);
    const plain = text.replace(/```[\s\S]*?```/g, '').replace(/`[^`\n]*`/g, '');
    const links = [...[...plain.matchAll(/\]\(([^)\s]+)\)/g)].map((m) => m[1]), ...blocks(text).filter((b) => b.kind === 'picture').flatMap((b) => b.all)];
    for (const link of links.filter((x) => !/^https?:/.test(x))) {
      const [to, id] = link.split('#');
      const at = new URL(to || file.split('/').pop(), new URL(file, ROOT));
      if (!existsSync(at)) wrong.push(`${file}: ${link} does not exist`);
      else if (id && !page(at.href.slice(ROOT.href.length)).includes(id)) wrong.push(`${file}: there is no heading for ${link}`);
    }
  }
  const missing = (file, names) => { const text = read(file); for (const name of names) if (!text.includes(name)) wrong.push(`${file} does not name ${name}`); };
  const files = (dir) => readdirSync(new URL(dir, ROOT)).filter((f) => f.endsWith('js'));
  const source = files('src/').map((f) => read(`src/${f}`)).join('\n');
  missing('docs/architecture.md', files('src/').map((f) => `\`${f}\``));
  missing('CONTRIBUTING.md', files('test/').filter((f) => f.includes('.test.')).map((f) => `\`test/${f}\``));
  const api = 'docs/api.md';
  missing(api, Object.keys(offers).map((x) => `\`${x}`).filter((x) => x !== '`Server'));
  const options = /^const OPTIONS = \{([\s\S]*?)^\};/m.exec(read('src/cli.js'))[1];
  missing(api, [...options.matchAll(/'?([a-z-]+)'?: \{ type: '\w+'(?:, (?:default: (true)|short: '\w'))?/g)].map(([, name, on]) => `\`--${on ? 'no-' : ''}${name}`));
  missing(api, [...new Set([...source.matchAll(/env\.([A-Z][A-Z\d_]+)|'([A-Z]+_API_KEY)'/g)].map((m) => m[1] || m[2]))].filter((x) => x !== 'PATH').map((x) => `\`${x}\``));
  missing(api, [...source.matchAll(/^ {2}name: '(\w+)',\n\s+title:/gm)].map((m) => `### \`${m[1]}\``));
  return wrong;
}
