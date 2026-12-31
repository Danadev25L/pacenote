/** Puts the measured numbers into the texts, and finds what no longer fits: broken links, and things in the code that no text names. */
import { existsSync, writeFileSync } from 'node:fs';
import { blocks } from './markdown.mjs';
import { all, files, lightpanda, price, read, ROOT, weights } from './rust.mjs';

export const TEXTS = ['docs/architecture.md', 'docs/decisions.md', 'docs/api.md', 'SECURITY.md', 'CONTRIBUTING.md', 'CHANGELOG.md'];

const show = (x) => (typeof x === 'number' && Number.isInteger(x) && x >= 1000 ? x.toLocaleString('en-US') : String(x));
const signed = (x, digits) => `${x < 0 ? '−' : '+'}${Math.abs(x).toFixed(digits)}`;

/** Of the two ways to show the full page, the one with more right answers counts. */
export const better = (exam) => (exam.quote.right >= exam.page.right ? 'quote' : 'page');

/** What can stand in a marker `<!--=…-->` of a text. */
const words = (n) => ({
  ...n, lightpanda, weights: Object.keys(weights).length, small: price('claude-haiku-5-5'), strong: price('claude-opus-5-6'),
  best: n.exam[better(n.exam)], against: n.exam.against[better(n.exam)],
  weight: (name) => { if (!(name in weights)) throw new Error(`The model has no weight "${name}"`); return signed(weights[name], 2); },
  pct: (a, b) => ((100 * a) / b).toFixed(1), times: (a, b) => Math.round(a / b), usd: (x, digits = 2) => x.toFixed(digits), seconds: (ms) => (ms / 1000).toFixed(1),
  span: ([a, b]) => `${show(a)} to ${show(b)}`,
  range: ([mean, from, to]) => `${signed(mean, 1)} points, 95 % range ${from < 0 ? '−' : ''}${Math.abs(from).toFixed(1)} to ${to < 0 ? '−' : ''}${Math.abs(to).toFixed(1)}`,
});

/** @returns {string[]} the files that have changed */
export function refresh(n) {
  const known = words(n);
  const value = (what) => { const v = new Function(...Object.keys(known), `return (${what})`)(...Object.values(known)); if (v === undefined || Number.isNaN(v)) throw new Error(`docs/numbers.json has nothing for ${what}`); return show(v); };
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
    if (/\$\d/.test(text.replace(/<!--=.+?-->.*?<!--\/-->/g, ''))) wrong.push(`${file}: an amount in dollars is typed by hand. Take it from docs/numbers.json or src/ai.rs`);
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
  missing('docs/architecture.md', [...files('src/'), ...files('js/').map((f) => `js/${f}`)].map((f) => `\`${f}\``));
  missing('CONTRIBUTING.md', files('tests/').filter((f) => /^\w+\.rs$/.test(f)).map((f) => `\`tests/${f}\``));
  const api = 'docs/api.md';
  missing(api, all('src/cli.rs', /^ {4}(text|switch|usual)\("([a-z-]+)"/gm).map(([kind, name]) => `\`--${kind === 'usual' ? 'no-' : ''}${name}`));
  // What only the program itself or the computer needs is no setting.
  const inner = /^(PATH|BROWSER|FOLDER|APPDATA|LIGHTPANDA_DISABLE_TELEMETRY)$/;
  const settings = files('src/').flatMap((f) => [...read(`src/${f}`).matchAll(/\b(?:var|var_os|setting)\("([A-Z][A-Z\d_]+)"|"([A-Z]+_API_KEY)"/g)].map((m) => m[1] ?? m[2]));
  missing(api, [...new Set(settings)].filter((x) => !inner.test(x)).map((x) => `\`${x}\``));
  missing(api, all('src/mcp.rs', /^ {8}"name": "(\w+)",/gm).map(([name]) => `### \`${name}\``));
  return wrong;
}
