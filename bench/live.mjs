/**
 * Real tasks on real websites, checked against an official source of the same day.
 *
 *   node bench/live.mjs [--only name,name] [--times 2] [--parallel 4] [--out results.jsonl]
 *
 * Every task is done twice. The second time the way is known, so it should cost next to nothing.
 * All websites here are public, need no account of your own, and nothing is bought or posted.
 */
import { appendFileSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';
import { Browser, report, run, Trails } from '../src/index.js';

const get = (url) => fetch(url, { headers: { 'user-agent': 'pacenote-bench' } });
const json = async (url) => (await get(url)).json();
const text = async (url) => (await get(url)).text();
const has = (...words) => async (a) => [words.every((w) => a.toLowerCase().includes(w)), words.join(' + ')];
const plain = (s) => s.toLowerCase().replace(/&#x27;|&#39;/g, "'").replace(/[^\p{L}\p{N}]+/gu, ' ').trim();

/** `check` returns whether the answer is right, and what would have been right. */
export const TASKS = [
  { name: 'wikipedia', start: 'https://en.wikipedia.org/wiki/Main_Page', task: 'In which year was the architect of the Sydney Opera House born?', check: has('1918') },
  { name: 'pypi', start: 'https://pypi.org', task: 'What is the newest version of the Python package requests?',
    async check(a) { const v = (await json('https://pypi.org/pypi/requests/json')).info.version; return [a.includes(v), v]; } },
  { name: 'github', start: 'https://github.com/astral-sh/uv', task: 'What is the version number of the latest release of this project?',
    // This address leads to the newest one. The API would say it too, but it stops answering after 60 questions an hour.
    async check(a) { const v = (await get('https://github.com/astral-sh/uv/releases/latest')).url.split('/').pop(); return [a.includes(v), v]; } },
  { name: 'hackernews', start: 'https://news.ycombinator.com', task: 'What is the title of the story in first place right now?',
    async check(a) {
      const ids = (await json('https://hacker-news.firebaseio.com/v0/topstories.json')).slice(0, 4);
      const top = await Promise.all(ids.map((i) => json(`https://hacker-news.firebaseio.com/v0/item/${i}.json`)));
      return [top.some((x) => plain(a).includes(plain(x.title))), top[0].title];
    } },
  { name: 'books', start: 'https://books.toscrape.com', task: 'What is the title and the price of the cheapest book in the category Travel?',
    async check(a) {
      const page = await text('https://books.toscrape.com/catalogue/category/books/travel_2/index.html');
      const [[title, price]] = [...page.matchAll(/title="([^"]+)"[\s\S]*?£([\d.]+)/g)].map((m) => [m[1], Number(m[2])]).sort((x, y) => x[1] - y[1]);
      return [a.includes(String(price)), `${title}, ${price}`];
    } },
  { name: 'shop', start: 'https://www.saucedemo.com', task: 'Log in as standard_user with the password secret_sauce, put the cheapest product into the cart and tell me its name and price.', check: has('onesie', '7.99') },
  { name: 'todo', start: 'https://demo.playwright.dev/todomvc', task: 'Add the three things "buy milk", "call Ana" and "pay rent" to the list, mark "call Ana" as done, and tell me how many items are left.', check: has('2') },
  { name: 'login', start: 'https://the-internet.herokuapp.com/login', task: 'Log in as tomsmith with the password SuperSecretPassword! and tell me what the message says.', check: has('logged into a secure area') },
  { name: 'holiday', start: 'https://www.gov.uk/bank-holidays', task: 'What is the date of the first bank holiday in Scotland in April or later in 2027?',
    async check(a) {
      const next = (await json('https://www.gov.uk/bank-holidays.json')).scotland.events.find((x) => x.date >= '2027-04-01');
      const d = new Date(`${next.date}T12:00Z`);
      const month = d.toLocaleString('en', { month: 'long', timeZone: 'UTC' });
      return [a.includes(next.date) || (a.includes(month) && new RegExp(`\\b${d.getUTCDate()}(st|nd|rd|th)?\\b`).test(a)), `${d.getUTCDate()} ${month}`];
    } },
  { name: 'python', start: 'https://docs.python.org/3/', task: 'In which version of Python was the function math.cbrt added?', check: has('3.11') },
  { name: 'rubygems', start: 'https://rubygems.org', task: 'What is the newest version of the gem nokogiri, and on which date did it come out?', async check(a) {
    const { version, version_created_at: at } = await json('https://rubygems.org/api/v1/gems/nokogiri.json');
    return [a.includes(version), version, at];
  } },
  { name: 'gutenberg', start: 'https://www.gutenberg.org', task: 'What is the ebook number of Moby Dick by Herman Melville in this library?', async check(a) { return [/\b(2701|15|2489)\b/.test(a), '2701']; } },
  { name: 'quotes', start: 'https://quotes.toscrape.com', task: 'When and where was the author of the quote "The person, be it gentleman or lady, who has not pleasure in a good novel, must be intolerably stupid." born?', check: has('1775', 'steventon') },
];

const OPTIONS = {
  only: { type: 'string' }, times: { type: 'string', default: '2' }, parallel: { type: 'string', default: '4' }, out: { type: 'string', default: 'live.jsonl' },
  memory: { type: 'string' }, report: { type: 'string' }, browser: { type: 'string' }, seconds: { type: 'string', default: '150' },
};

async function main() {
  const { values: o } = parseArgs({ options: OPTIONS });
  const queue = TASKS.filter((t) => !o.only || o.only.split(',').includes(t.name));
  const memory = o.memory || mkdtempSync(join(tmpdir(), 'pacenote-live-'));
  const browser = await Browser.launch({ browser: o.browser });
  const traces = [];
  const all = [];

  const one = async (t, time) => {
    const r = await run(t.task, { browser, start: t.start, trails: new Trails(memory), maxSteps: 25, signal: AbortSignal.timeout(Number(o.seconds) * 1000) });
    const [right, truth] = r.ok ? await t.check(r.answer).catch((e) => [null, e.message]) : [false, ''];
    const line = { name: t.name, time, ok: r.ok, right, answer: r.answer, truth, why: r.why, turns: r.turns, calls: r.spent.calls, tokens: r.spent.in + r.spent.out, cost: r.spent.cost, ms: r.ms, known: r.known, steps: r.route?.steps.length };
    all.push(line);
    traces.push(r.trace);
    appendFileSync(o.out, `${JSON.stringify(line)}\n`);
    const said = (r.answer || r.why || '').replace(/\s+/g, ' ').slice(0, 110);
    console.log(`${right ? 'right' : 'WRONG'} ${t.name.padEnd(11)} #${time} ${(r.ms / 1000).toFixed(1).padStart(6)} s ${String(line.calls).padStart(3)} calls ${String(line.tokens).padStart(7)} tokens  $${line.cost.toFixed(4)}  ${r.known ? 'known  ' : ''}${said}${right ? '' : `   [should be: ${truth}]`}`);
    return r.ok;
  };

  await Promise.all(Array.from({ length: Number(o.parallel) }, async () => {
    for (let t = queue.shift(); t; t = queue.shift()) for (let k = 1; k <= Number(o.times); k++) if (!await one(t, k)) break;
  }));
  await browser.close();
  if (o.report) writeFileSync(o.report, report(traces, { title: 'Real tasks on real websites' }));

  for (const k of new Set(all.map((x) => x.time))) {
    const l = all.filter((x) => x.time === k);
    const mean = (f) => l.reduce((a, x) => a + f(x), 0) / l.length;
    console.log(`time ${k}: ${l.filter((x) => x.right).length} of ${l.length} right, on average ${(mean((x) => x.ms) / 1000).toFixed(1)} s, ${mean((x) => x.calls).toFixed(1)} calls, ${Math.round(mean((x) => x.tokens))} tokens, $${mean((x) => x.cost).toFixed(4)}`);
  }
}
if (import.meta.url === pathToFileURL(process.argv[1] || '').href) await main();
