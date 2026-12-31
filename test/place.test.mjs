import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { after, before, test } from 'node:test';
import { Browser } from '../src/engine.js';
import { lines, outline } from '../src/outline.js';
import { remember, reread, shows } from '../src/place.js';

/** The page a test wants to see next. */
let html = '';
let server;
let browser;
let page;
before(async () => {
  server = createServer((q, r) => { r.setHeader('content-type', 'text/html; charset=utf-8'); r.end(`<!doctype html><title>x</title><body>${html}</body>`); });
  await new Promise((ok) => { server.listen(0, '127.0.0.1', ok); });
  browser = await Browser.launch({ browser: process.env.TEST_BROWSER });
  page = await browser.newPage();
});
after(async () => { await browser.close(); server.close(); });
const look = async (body) => { html = body; await page.goto(`http://127.0.0.1:${server.address().port}/`); return page.index(); };

/** Learns on one page and reads on others. What comes back is the answer, or `null` if the AI has to look again. */
async function learn(goal, answer, body, o = {}) {
  const at = remember(await look(body), answer, { goal, ...o });
  return { at, read: async (other, inputs = o.inputs) => { if (!at) return null; const r = reread(await look(other), at, { goal: o.ask?.(inputs) ?? goal, inputs }); return r.sure ? r.answer : null; } };
}

const facts = (price, stock, more = '') => `<h1>Blue mug</h1><p>A mug for every day.</p><dl><dt>Price</dt><dd>£${price}</dd><dt>In stock</dt><dd>${stock}</dd>${more}</dl><p>Ships from Porto.</p>`;

test('reads the value of today next to the same label', async () => {
  const { at, read } = await learn('How much is the blue mug?', '£12.50', facts('12.50', 7));
  assert.ok(at);
  assert.equal(await read(facts('14.00', 3)), '£14.00');
  assert.equal(await read(`<div>Sale until Sunday!</div>${facts('9.99', 3, '<dt>Colour</dt><dd>blue</dd>')}`), '£9.99', 'other things around it do no harm');
});

test('asks the AI again when the place is gone, empty, or not the only one', async () => {
  const { read } = await learn('How much is the blue mug?', '£12.50', facts('12.50', 7));
  assert.equal(await read('<h1>Blue mug</h1><p>No longer available.</p>'), null, 'the label is gone');
  assert.equal(await read(facts('0', 7).replace('£0', 'Loading…')), null, 'the page is not ready');
  assert.equal(await read(facts('12.50', 7).replace('£12.50', 'n/a')), null);
  assert.equal(await read(facts('14.00', 7, '<dt>Price</dt><dd>£11.00</dd>')), null, 'two prices: which one is meant?');
  assert.equal(await read(facts('14.00', 7).replace('£14.00', '£14.00 £11.00')), null, 'an old and a new price');
  assert.equal(await read(facts('14.00', 7).replace('£14.00', '14 days')), null, 'that is not a price');
});

test('all places that are still there must say the same', async () => {
  const both = (a, b) => `<h1>Tool</h1><table><tr><th>Latest version</th><td>${a}</td></tr><tr><th>Licence</th><td>MIT</td></tr></table><p>Install version ${b} with one command.</p>`;
  const { at, read } = await learn('What is the latest version of the tool?', '2.4.1', both('2.4.1', '2.4.1'));
  assert.equal(at.facts[0].places.length, 2);
  assert.equal(await read(both('2.5.0', '2.5.0')), '2.5.0');
  assert.equal(await read(both('2.5.0', '2.4.1')), null);
});

const city = (name, land, people, mayor) => `<h1>${name}</h1><p>${name} is a city.</p><table><tr><th>Country</th><td>${land}</td></tr><tr><th>Population</th><td>${people}</td></tr><tr><th>Mayor</th><td><a href="#m">${mayor}</a> <a href="#1">[4]</a></td></tr></table>`;

test('the same question for another input', async () => {
  const ask = ({ city: c }) => `What is the population of ${c}?`;
  const inputs = { city: 'Lisbon' };
  const { at, read } = await learn(ask(inputs), 'Lisbon has a population of 545,796.', city('Lisbon', 'Portugal', '545,796', 'Ana Reis'), { inputs, ask });
  assert.equal(at.say, '{city} has a population of {1}.');
  assert.ok(shows(at, 'city'), 'the page names the input, so it cannot be about something else unnoticed');
  assert.equal(await read(city('Oslo', 'Norway', '717,710', 'Per Dahl'), { city: 'Oslo' }), 'Oslo has a population of 717,710.');
});

test('names are read whole, without footnotes, across links', async () => {
  const inputs = { city: 'Lisbon' };
  const ask = ({ city: c }) => `Who is the mayor of ${c}?`;
  const { read } = await learn(ask(inputs), 'Ana Reis', city('Lisbon', 'Portugal', '545,796', 'Ana Reis'), { inputs, ask });
  assert.equal(await read(city('Oslo', 'Norway', '717,710', 'Kari van der Berg'), { city: 'Oslo' }), 'Kari van der Berg');
  const licence = (l) => `<h1>Tool</h1><p>Licence: ${l}</p><p>Size: 3 MB</p>`;
  const two = await learn('Which licence does the tool have?', 'MIT', licence('<a href="/m">MIT</a>'));
  assert.equal(await two.read(licence('<a href="/m">MIT</a> OR <a href="/a">Apache-2.0</a>')), 'MIT OR Apache-2.0');
});

test('never remembers what is a new question every day', async () => {
  const list = `<h1>Mugs</h1><ul>${[['Red', 8], ['Blue', 6], ['Green', 9]].map(([n, p]) => `<li><h3>${n} mug</h3><span>£${p}.00</span></li>`).join('')}</ul>`;
  const no = async (goal, answer, body) => assert.equal((await learn(goal, answer, body)).at, null, goal);
  await no('What is the cheapest mug?', 'Blue mug', list);
  await no('Which is the first mug in the list?', 'Red mug', list);
  await no('Which colours are there?', 'Red, Blue and Green', list);
  await no('Which mug should I take, the red or the blue one?', 'Blue', list);
  await no('Is the shop open?', 'Yes, probably', list);
});

test('a place that has nothing to do with the question is tried out first', async () => {
  const body = (who) => `<h1>Lamp</h1><p>A lamp by ${who}</p><p>Made of steel</p>`;
  const goal = 'Whose work is this?';
  const first = remember(await look(body('Ida Holm')), 'Ida Holm', { goal });
  assert.equal(reread(await look(body('Jon Rask')), first, { goal }).sure, false, 'on trial');
  const second = remember(await look(body('Jon Rask')), 'Jon Rask', { goal, old: first });
  const r = reread(await look(body('Mia Lund')), second, { goal });
  assert.deepEqual([r.sure, r.answer], [true, 'Mia Lund'], 'the AI and the place said the same new thing');
});

test('two pages teach what may differ', async () => {
  const body = (name, version, text) => `<h1>${name} ${version}</h1><p>${text}</p><p>Install it today.</p>`;
  const goal = (n) => `Which version of ${n} is out?`;
  const a = remember(await look(body('requests', '2.34.2', 'HTTP for humans')), '2.34.2', { goal: goal('requests'), inputs: { name: 'requests' } });
  const b = remember(await look(body('flask', '3.1.2', 'A small framework')), '3.1.2', { goal: goal('flask'), inputs: { name: 'flask' }, old: a });
  const r = reread(await look(body('rich', '14.0.0', 'Colours in the terminal')), b, { goal: goal('rich'), inputs: { name: 'rich' } });
  assert.deepEqual([r.sure, r.answer], [true, '14.0.0']);
});

test('fills in a form without an AI', async () => {
  const inputs = { city: 'Lisbon' };
  const ask = ({ city: c }) => `Country and population of ${c}`;
  const data = { city: 'Lisbon', population: 545796, more: { country: 'Portugal' } };
  const at = remember(await look(city('Lisbon', 'Portugal', '545,796', 'Ana Reis')), 'Portugal, 545,796', { goal: ask(inputs), inputs, data, tag: 'a' });
  // Two values in a row could be a list, so the sentence is not kept. With labels it is.
  assert.equal(at, null);
  const told = remember(await look(city('Lisbon', 'Portugal', '545,796', 'Ana Reis')), 'Country: Portugal. Population: 545,796.', { goal: ask(inputs), inputs, data, tag: 'a' });
  const r = reread(await look(city('Oslo', 'Norway', '717,710', 'Per Dahl')), told, { goal: ask({ city: 'Oslo' }), inputs: { city: 'Oslo' } });
  assert.equal(r.sure, true);
  assert.deepEqual(r.data, { city: 'Oslo', population: 717710, more: { country: 'Norway' } });
});

test('dates, times ago and numbers with spaces', async () => {
  const body = (d, ago, n) => `<h1>Tool</h1><p>Released: ${d} (${ago})</p><p>Downloads: ${n}</p>`;
  const when = await learn('When was the tool released?', 'May 14, 2026', body('May 14, 2026', '3 days ago', '1 234 567'));
  assert.equal(await when.read(body('Jun 2, 2026', 'yesterday', '1 240 001')), 'Jun 2, 2026');
  const many = await learn('How many downloads does the tool have?', '1 234 567', body('May 14, 2026', '3 days ago', '1 234 567'));
  assert.equal(await many.read(body('Jun 2, 2026', 'yesterday', '1 240 001')), '1 240 001');
});

test('one line is one line, whatever it is made of', async () => {
  const o = outline(await look('<h1>Tool</h1><p>By <a href="/a">Ana</a>, <b>Ben</b> and <a href="/c">Cem</a> (in <a href="/p">Porto</a>).<sup><a href="#1">[1]</a></sup></p><div><span>Licence</span><span>MIT</span></div><div style="display:flex"><div>left</div><div>right</div></div>'));
  assert.deepEqual(lines(o).map((l) => l.text), ['Tool', 'By Ana, Ben and Cem (in Porto).', 'LicenceMIT', 'left', 'right']);
});
