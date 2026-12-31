import assert from 'node:assert/strict';
import { mkdir, mkdtemp, readFile, rm, stat, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, before, test } from 'node:test';
import { pathToFileURL } from 'node:url';
import { asPlaywright, batch, Browser, elementAt, findChrome, loadLogin, notesFor, report, run, saveLogin, Trails } from '../src/index.js';
import { numbers } from './fake.mjs';
import { testSite } from './site.mjs';

let site;
let browser;
let dir;
before(async () => {
  dir = await mkdtemp(join(tmpdir(), 'pacenote-tools-'));
  process.env.PACENOTE_HOME = join(dir, 'home');
  [site, browser] = await Promise.all([testSite(), Browser.launch({ browser: process.env.TEST_BROWSER || 'lightpanda' })]);
});
after(async () => { await browser.close(); await site.close(); await rm(dir, { recursive: true, force: true }); });

/** An AI that knows how to book a table, whoever it is for. */
const booker = () => {
  const ai = {
    model: 'fake', calls: 0, now: 0, most: 0,
    async ask({ system, text, schema }) {
      ai.calls++;
      ai.now++;
      ai.most = Math.max(ai.most, ai.now);
      await new Promise((ok) => { setTimeout(ok, 60); });
      ai.now--;
      const goal = /TASK: (.*)/.exec(text)?.[1] || '';
      const [, name, guests] = /for (.+?) with (\d guests?)/.exec(goal) || [];
      const back = (t) => ({ text: t, json: schema ? JSON.parse(t) : undefined, in: 100, out: 10, cost: 0.001, ms: 1 });
      if (system.startsWith('You check')) return back('{"done":true,"missing":""}');
      if (system.startsWith('You turn one')) return back(JSON.stringify({ inputs: [{ name: 'name', value: name }, { name: 'guests', value: guests }], answer: false }));
      if (/PAGE: Booked/.test(text)) return back('done Booked');
      if (!name) return back('fail this is not about a table');
      return back(numbers(`type <Name> ${name}\nselect <Guests> ${guests}\nclick <Book now>`, text));
    },
  };
  return ai;
};
const start = () => `${site.url}/form`;

test('a batch: the first one learns the way, the others follow without the AI', async () => {
  const ai = booker();
  const jobs = [
    ...['Ana with 1 guest', 'Bo with 2 guests', 'Cy with 3 guests', 'Di with 1 guest', 'Ed with 2 guests'].map((x) => ({ task: `Book a table for ${x}`, start: start() })),
    { task: 'Sell the restaurant', start: start() },
    { task: 'Book a table for Flo with 2 guests', start: 'http://127.0.0.1:1/' },
  ];
  const seen = [];
  const all = await batch(jobs, { browser, ai, strong: false, trails: new Trails(join(dir, 'batch')), parallel: 4, done: (r, j) => seen.push(j.task) });
  assert.deepEqual(all.map((r) => r.ok), [true, true, true, true, true, false, false]);
  assert.deepEqual(all.map((r) => r.known), [false, true, true, true, true, false, false]);
  assert.match(all[2].url, /who=Cy.*guests=3\+guests/);
  assert.equal(seen.length, 7);
  assert.equal(all.slice(1, 5).reduce((a, r) => a + r.spent.calls, 0), 0);
  const slow = booker();
  await batch(jobs.slice(0, 4), { browser, ai: slow, strong: false, trails: false, parallel: 2 });
  assert.equal(slow.most, 2, 'never more at once than allowed');
});

test('a batch stops when there is no AI at all', async () => {
  await assert.rejects(batch([{ task: 'a', start: start() }, { task: 'b', start: start() }], { browser, trails: false, strong: false, ai: { model: 'm', ask: async () => { throw Object.assign(new Error('no key'), { final: true }); } } }), /no key/);
});

test('the replay shows what a website says as text, never as a part of the page', async () => {
  const nasty = '</script><script>window.bad=1</script><img src=x onerror="window.bad=1"><!--';
  const r = await run(`Say ${nasty}`, { browser, start: site.url, trails: false, strong: false, check: false, ai: { model: 'm', ask: async () => ({ text: `done ${nasty}`, in: 1, out: 1, cost: 0, ms: 1 }) } });
  const html = report(r.trace);
  assert.equal(html.match(/<\/script>/g).length, html.match(/<script/g).length);
  assert.doesNotMatch(html, /window\.bad=1<\/script>|<img/);
  assert.match(html, /default-src 'none'/);
  const file = join(dir, 'r.html');
  await writeFile(file, html);
  const chrome = findChrome();
  if (!chrome) return;
  const { chromium } = await import('playwright-core');
  const b = await chromium.launch({ executablePath: chrome });
  try {
    const page = await b.newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(e.message));
    await page.goto(pathToFileURL(file).href);
    assert.equal(await page.evaluate('window.bad'), undefined);
    assert.ok((await page.textContent('body')).includes('<img src=x onerror'));
    assert.deepEqual(errors, []);
  } finally { await b.close(); }
});

test('a learned way becomes a Playwright script that works, and the notes work inside Playwright', { skip: !findChrome() }, async () => {
  const trails = new Trails(join(dir, 'export'));
  const { route } = await run('Book a table for Ana Silva with 3 guests', { browser, start: start(), ai: booker(), strong: false, trails });
  const code = asPlaywright(route, site.url);
  assert.match(code, /export async function bookATableFor\(page, input = \{ name: "Ana Silva", guests: "3 guests" \}\)/);
  await mkdir(join(dir, 'pw'), { recursive: true });
  await writeFile(join(dir, 'pw', 'way.mjs'), code);
  const { bookATableFor } = await import(pathToFileURL(join(dir, 'pw', 'way.mjs')).href);
  const { chromium } = await import('playwright-core');
  const b = await chromium.launch({ executablePath: findChrome() });
  try {
    const page = await b.newPage();
    await bookATableFor(page, { name: 'Bo Li', guests: '2 guests' });
    assert.match(page.url(), /who=Bo\+Li.*guests=2\+guests/);
    await page.goto(`${site.url}/big`);
    const n = await notesFor(page, { goal: 'Get a refund', budget: 500 });
    assert.equal(n.whole, false);
    const i = Number(/\[(\d+)\] Refund form/.exec(n.text)?.[1]);
    assert.ok(i, n.text);
    await (await elementAt(page, i)).click();
    await page.waitForURL('**/booked**');
  } finally { await b.close(); }
});

test('the exported script handles banners, rows, dates, secrets and tick boxes', () => {
  const p = (o) => ({ kind: 'control', css: '#x', hints: '', row: '', section: '', ...o });
  const code = asPlaywright({
    goal: 'Order {item} for {day}', inputs: { item: 'green tea', day: 'June 14 2027' }, start: '/shop?x=1', end: { path: '/thanks', title: '' }, learned: '2026-12-30',
    steps: [
      { verb: 'click', print: p({ role: 'button', name: 'Accept' }), maybe: true },
      { verb: 'click', print: p({ role: 'button', name: 'Add', row: '{item} $4' }) },
      { verb: 'type', value: '{day:us}', print: p({ role: 'textbox', name: 'Day' }), enter: true },
      { verb: 'type', value: '{{password}}', print: p({ role: 'password', name: 'Password' }) },
      { verb: 'click', state: 'on', print: p({ role: 'checkbox', name: 'I "agree"' }) },
      { verb: 'click', choose: true, print: p({ role: 'link', name: 'Cheapest: `$4`' }) },
      { verb: 'open', value: '/find/{item:plus}' },
      { verb: 'click', print: p({ role: 'button', name: 'Pay', css: 'iframe#pay >>> body > pay-form >>> button' }) },
      { verb: 'click', print: p({ role: 'clickable', name: '', css: 'my-menu >>> div > span:nth-of-type(2)' }) },
      { verb: 'click', print: p({ role: 'clickable', name: '', row: '{item} $4', css: 'body > ul > li:nth-of-type(3) > div > i' }) },
    ],
  }, 'https://shop.example');
  assert.match(code, /page\.frameLocator\("iframe#pay"\)\.getByRole\('button', \{ name: "Pay"/);
  assert.match(code, /page\.locator\("my-menu >> div > span:nth-of-type\(2\)"\)\.click/);
  assert.match(code, /hasText: input\.item \}\)\.last\(\)\.locator\("div > i"\)\.first\(\)\.click/);
  assert.match(code, /name: "Accept", exact: true \}\)\.first\(\)\.click\(\{ timeout: 3000 \}\)\.catch/);
  assert.match(code, /filter\(\{ hasText: input\.item \}\)\.last\(\)\.getByRole\('button', \{ name: "Add"/);
  assert.match(code, /\.fill\(us\(input\.day\)\);\n.*press\('Enter'\)/);
  assert.match(code, /fill\(process\.env\.PASSWORD\)/);
  assert.match(code, /name: "I \\"agree\\"", exact: true \}\)\.first\(\)\.check\(\)/);
  assert.match(code, /This was a choice for that day/);
  assert.match(code, /`\/find\/\$\{plus\(input\.item\)\}`/);
  assert.doesNotThrow(() => new Function(code.replace(/export /, '')));
});

test('a saved sign-in keeps only the cookies of its own site, in a private file', async () => {
  const state = { cookies: [{ name: 'a', value: '1', domain: '.shop.example' }, { name: 'b', value: '2', domain: 'login.shop.example' }, { name: 'c', value: '3', domain: '.ads.example' }, { name: 'd', value: '4', domain: 'evilshop.example' }] };
  const { file, cookies } = saveLogin('https://www.shop.example/login', state);
  assert.equal(cookies, 2);
  assert.equal((await stat(file)).mode & 0o777, 0o600);
  assert.deepEqual(loadLogin('shop.example/orders').cookies.map((c) => c.name), ['a', 'b']);
  assert.equal(loadLogin('https://ads.example'), undefined);
  assert.equal(loadLogin(''), undefined);
  assert.ok((await readFile(file, 'utf8')).length);
});

test('starts with a saved sign-in', async () => {
  const page = await browser.newPage({ state: { cookies: [{ name: 'me', value: 'ana', domain: '127.0.0.1', path: '/' }] } });
  await page.goto(site.url);
  assert.match(await page.eval('document.cookie'), /me=ana/);
  assert.ok((await page.saveState()).cookies.some((c) => c.name === 'me' && c.value === 'ana'));
  await page.close();
  const other = await browser.newPage();
  await other.goto(site.url);
  assert.equal(await other.eval('document.cookie'), '', 'a page without the sign-in does not have it');
  await other.close();
});
