import assert from 'node:assert/strict';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, before, test } from 'node:test';
import { run } from '../src/agent.js';
import { Browser } from '../src/engine.js';
import { Session } from '../src/session.js';
import { essence, explained, fits, local, Trails } from '../src/trail.js';
import { testSite } from './site.mjs';

let site;
let browser;
let dir;
before(async () => { [site, browser, dir] = await Promise.all([testSite(), Browser.launch({ browser: process.env.TEST_BROWSER || 'lightpanda' }), mkdtemp(join(tmpdir(), 'pacenote-test-'))]); });
after(async () => { await browser.close(); await site.close(); await rm(dir, { recursive: true, force: true }); });

/**
 * An AI that follows a script. `<Name>` in a line becomes the number of the control with that name,
 * looked up in what the agent showed, so a script only works if the notes are right.
 */
function actor(lines, { vars = [], answer = false, check = [], route } = {}) {
  const seen = [];
  const ai = {
    model: 'fake', seen, asked: 0,
    async ask({ system, text, schema }) {
      const back = (t) => ({ text: t, json: schema ? JSON.parse(t) : undefined, in: 100, out: 10, cost: 0.001, ms: 1 });
      if (system.startsWith('You check')) return back(JSON.stringify(check.shift() || { done: true, missing: '' }));
      if (system.startsWith('You turn one')) return back(JSON.stringify({ inputs: vars, answer }));
      if (system.startsWith('A web agent gets')) { seen.push(text); return back(JSON.stringify(route || { route: 0, inputs: [] })); }
      ai.asked++;
      seen.push(text);
      if (system.startsWith('You get a task and the text')) return back(/open (from [^.]+)\./.exec(text)?.[1] || 'NOT FOUND');
      if (system.startsWith('Put the result')) return back('{"hours":"10 to 12"}');
      const line = lines.shift();
      assert.ok(line, `the script is over, but the agent asks again:\n${text}`);
      const page = text.slice(text.lastIndexOf('\nPAGE:'));
      return back((typeof line === 'function' ? line(text) : line).replace(/<([^>]+)>/g, (_, name) => {
        const [row, what] = name.includes('/') ? name.split('/') : ['', name];
        const at = row ? page.indexOf(row) : 0;
        const m = new RegExp(`\\[(\\d+)\\][^\\[\\n]*${what}`).exec(page.slice(at));
        assert.ok(at >= 0 && m, `"${name}" is not in the notes:\n${page}`);
        return m[1];
      }));
    },
  };
  return ai;
}
let n = 0;
const fresh = () => new Trails(join(dir, String(++n)));
const go = (goal, path, ai, o = {}) => run(goal, { browser, start: site.url + path, ai, strong: false, trails: false, ...o });

test('detours are not remembered', async () => {
  const trails = fresh();
  const a = await go('What does product 123 cost?', '/', actor(['click <Zoo>', `open ${site.url}/product/123`, 'done £10.00'], { vars: [{ name: 'product', value: '123' }], answer: true }), { trails });
  assert.equal(a.answer, '£10.00', a.why);
  assert.deepEqual(a.route.steps.map((s) => [s.verb, s.value]), [['open', `${site.url}/product/{product:url}`]]);
  const b = await go('What does product 456 cost?', '/', actor([]), { trails });
  assert.deepEqual([b.answer, b.spent.calls, b.known], ['£99.00', 0, true], b.why);

  const step = (verb, led, more = {}) => ({ ok: true, moved: true, status: 200, cmd: { verb, ...more.cmd }, led, print: { role: 'link', name: 'Help' }, ...more, ...(more.cmd ? { cmd: { verb, ...more.cmd } } : {}) });
  const home = 'https://shop.test';
  const kept = (acts, asks) => essence(acts, asks).map((x) => x.led.replace(home, ''));
  const search = step('type', `${home}/find?q=green+tea`, { cmd: { value: 'green tea', enter: true }, print: { role: 'searchbox', name: 'Search' } });
  const page = step('open', `${home}/item/7`);
  // Only a question lets go of steps on the same website, and only if nothing at all was done there.
  assert.deepEqual(kept([step('click', `${home}/help`), search, page], true), ['/item/7']);
  assert.deepEqual(kept([step('click', `${home}/help`), search, page], false), ['/help', '/find?q=green+tea', '/item/7']);
  assert.deepEqual(kept([step('click', `${home}/bag`, { print: { role: 'link', name: 'Add to bag' } }), page], true), ['/bag', '/item/7']);
  assert.deepEqual(kept([step('type', `${home}/me`, { cmd: { value: '{{password}}', enter: true }, print: { role: 'password', name: 'Password' } }), step('click', `${home}/help`), page], true), ['/me', '/help', '/item/7']);
  // Another website and an error are always detours. What comes after the address always stays.
  assert.deepEqual(kept([step('click', `${home}/bag`), step('click', 'https://help.test/a'), step('click', 'https://help.test/b'), page, step('click', `${home}/pay`)], false), ['/bag', '/item/7', '/pay']);
  assert.deepEqual(kept([step('click', `${home}/old`, { status: 404 }), page], false), ['/item/7']);
});

test('waits where it had to wait before, and finds the same kind of link for another name', async () => {
  const trails = fresh();
  const ask = (name, ai) => go(`What is the newest version of ${name}?`, '/packages', ai, { trails });
  const a = await ask('requests', actor(['type <Search packages> requests +enter', 'wait 3', 'click <requests 2026>', 'done 2.34.2'], { vars: [{ name: 'package', value: 'requests' }], answer: true }));
  assert.equal(a.answer, '2.34.2', a.why);
  assert.deepEqual(a.route.steps.map((s) => [s.verb, Boolean(s.slow)]), [['type', false], ['click', true]]);
  const b = await ask('flask', actor([]));
  assert.deepEqual([b.answer, b.spent.calls, b.known], ['3.1.3', 0, true], b.why);
});

test('a healed way still waits where it had to wait before', async () => {
  const trails = fresh();
  Object.assign(site.now, { check: 500, gone: '/package/Flask' });
  const ask = (name, lines) => go(`Open the page of ${name}`, '/packages', actor(lines, { vars: [{ name: 'package', value: name }] }), { trails });
  const waits = (r) => r.route.steps.map((s) => [s.verb, Boolean(s.slow)]);
  assert.deepEqual(waits(await ask('requests', ['type <Search packages> requests +enter', 'wait 1', 'click <requests 2026>', 'done'])), [['type', false], ['click', true]]);
  // The known link leads to an error page now, so the AI does this step. The error is no part of the new way.
  const b = await ask('flask', ['click <Flask Admin>', 'done']);
  assert.equal(b.ok, true, b.why);
  assert.deepEqual(waits(b), [['type', false], ['click', true]]);
  Object.assign(site.now, { check: 2500, gone: '' });

  // The wait counts for the step that is left over when two become one.
  const step = (verb, value, print) => ({ ok: true, cmd: { verb, value }, url: 'https://shop.test/', print });
  const field = { role: 'textbox', name: 'Name', css: '#name' };
  assert.deepEqual(essence([step('wait'), step('click', undefined, field), step('type', 'Ana', field), step('type', 'Bo', field)]).map((x) => [x.cmd.value, x.slow]), [['Bo', true]]);
});

test('waits long for a page that is still busy, and not for one that has settled on something else', async (t) => {
  t.mock.timers.enable({ apis: ['Date'] });
  const [link, other] = ['Results', 'Sign in'].map((n, i) => ({ i: i + 1, k: 'control', r: 'link', n }));
  const text = { i: 3, k: 'text', t: 'One moment, please.' };
  /** Walks a way of one step on a page that shows only `first`, and the link after `ms`. Returns how it ended, and after how many seconds. */
  const walk = async (ms, first, { slow = true, open = false } = {}) => {
    const t0 = Date.now();
    const rest = async (x) => t.mock.timers.tick(x);
    const settle = async ({ timeout, idle }) => { await rest(Math.min(timeout, Math.max(30, t0 + idle - Date.now()))); return Date.now() - t0 >= idle; };
    const s = new Session({ browser: { kind: 'none' }, requests: open ? [{}] : [], rest, settle, call: async () => 0 }, { guard: { hide: (x) => x } });
    s.see = async () => { s.snap = { nodes: Date.now() - t0 < ms ? [first] : [link] }; s.where = { url: 'https://slow.test/', title: '' }; };
    s.act = async () => { s.told.push('clicked'); return { ok: true, node: link }; };
    await s.see();
    s.startUrl = s.where.url;
    s.way = { route: { inputs: {}, steps: [{ verb: 'click', print: { role: 'link', name: 'Results' }, ...(slow ? { slow } : {}) }] }, inputs: {}, from: 'here', k: 0, healed: 0, asked: 0 };
    const halt = await s.walk();
    return [halt?.why || 'found', Math.floor((Date.now() - t0) / 1000)];
  };
  assert.deepEqual(await walk(1000, text), ['found', 1], 'goes on as soon as it is there');
  assert.deepEqual(await walk(20000, text), ['found', 20], 'a page with nothing to use may still be checking its visitor');
  assert.deepEqual(await walk(Infinity, text), ['lost', 30], 'but nobody waits for ever');
  assert.deepEqual(await walk(Infinity, other), ['lost', 8], 'a page with something else to use will not change any more');
  assert.deepEqual(await walk(14000, other, { open: true }), ['found', 14], 'unless a request is still open');
  assert.deepEqual(await walk(Infinity, other, { open: true }), ['lost', 15]);
  assert.deepEqual(await walk(20000, text, { slow: false }), ['lost', 0], 'nobody had to wait here before');
});

test('does a task, learns the way, and does it again with other values without the AI', async () => {
  const trails = fresh();
  const vars = [{ name: 'name', value: 'Ana Silva' }, { name: 'guests', value: '3 guests' }, { name: 'day', value: 'June 14 2027' }];
  const first = actor(['click <Form>\nnext: name field', 'type <Name> Ana Silva\nselect <Guests> 3 guests\ntype <Day> 06/14/2027\nclick <Book now>', 'done Booked'], { vars });
  const a = await go('Book a table for Ana Silva, 3 guests, on June 14 2027', '/', first, { trails });
  assert.equal(a.ok, true, a.why);
  assert.match(a.url, /who=Ana\+Silva.*guests=3\+guests.*day=2027-06-14/);
  assert.equal(a.route.goal, 'Book a table for {name}, {guests}, on {day}');

  const second = actor([]);
  const b = await go('Book a table for Bo Li, 2 guests, on July 1, 2027', '/', second, { trails: new Trails(join(dir, String(n))) });
  assert.equal(b.ok, true, b.why);
  assert.equal(second.asked, 0, 'the second time needs no AI at all');
  assert.equal(b.spent.calls, 0);
  assert.match(b.url, /who=Bo\+Li.*guests=2\+guests.*day=2027-07-01/);
});

test('finds the right row, whatever its place, and closes banners only if they are there', async () => {
  const trails = fresh();
  site.reset();
  const first = actor(['click <Accept>', 'click <Green tea/Add to cart>', 'done'], { vars: [{ name: 'item', value: 'green tea' }] });
  assert.equal((await go('Add green tea to the cart', '/shop', first, { trails })).ok, true);
  assert.deepEqual(site.cart(), ['tea']);
  const second = actor([]);
  const b = await go('Add tea pot to the cart.', '/shop', second, { trails });
  assert.equal(b.ok, true, b.why);
  assert.deepEqual(site.cart(), ['tea', 'pot']);
  // Something that is not on sale: the AI is asked instead of taking a wrong one.
  const third = actor(['fail there is no red cup']);
  const c = await go('Add red cup to the cart', '/shop', third, { trails });
  assert.equal(c.ok, false);
  assert.deepEqual(site.cart(), ['tea', 'pot']);
});

test('a choice of the day is made anew every time', async () => {
  const trails = fresh();
  site.reset();
  const first = actor(['click <Green tea/Add to cart>', 'done']);
  await go('Add the cheapest tea to the cart', '/room', first, { trails });
  site.now.goods = [['pot', 'Tea pot', 25], ['tea', 'Green tea', 14], ['tin', 'Black tea', 6]];
  const second = actor(['click <Black tea/Add to cart>', 'done']);
  const b = await go('Add the cheapest tea to the cart', '/room', second, { trails });
  assert.equal(b.ok, true, b.why);
  assert.equal(b.known, true);
  assert.match(second.seen[0], /Back then the next step was: clicked "Add to cart".*choice for that day/);
  assert.ok(b.trace.steps.some((x) => x.did.some((d) => d.say.includes('clicked "Add to cart" of "Black tea, $6.00"'))), 'the history says which one');
  assert.deepEqual(site.cart(), ['tea', 'tin']);
});

test('heals a route when the website has changed', async () => {
  const trails = fresh();
  site.reset();
  const vars = [{ name: 'item', value: 'black tea' }];
  await go('Put black tea in the cart', '/room', actor(['click <Black tea/Add to cart>', 'done'], { vars }), { trails });
  site.now.add = 'Into the basket';
  const second = actor(['click <Tea pot/Into the basket>', 'done']);
  const b = await go('Put tea pot in the cart', '/room', second, { trails });
  assert.equal(b.ok, true, b.why);
  assert.match(second.seen[0], /That did not work now/);
  const third = actor([]);
  const c = await go('Put green tea in the cart', '/room', third, { trails });
  assert.equal(c.ok, true, c.why);
  assert.equal(third.asked, 0, 'the healed route works without the AI');
  assert.deepEqual(site.cart(), ['tin', 'pot', 'tea']);
  site.now.add = 'Add to cart';
});

test('the same task in other words', async () => {
  const trails = fresh();
  site.reset();
  await go('Add green tea to the cart', '/room', actor(['click <Green tea/Add to cart>', 'done'], { vars: [{ name: 'item', value: 'green tea' }] }), { trails });
  const second = actor([], { route: { route: 1, inputs: [{ name: 'item', value: 'black tea' }] } });
  const b = await go('Please put black tea into my cart', '/room', second, { trails });
  assert.equal(b.ok, true, b.why);
  assert.equal(second.asked, 0);
  assert.deepEqual(site.cart(), ['tea', 'tin']);
});

test('answers questions, again from the page of today', async () => {
  const trails = fresh();
  const first = actor(['find refund desk', 'read When is the refund desk open?', 'done from 10 to 12 on Tuesdays'], { answer: true });
  const a = await go('When is the refund desk open?', '/big', first, { trails, schema: { type: 'object' } });
  assert.equal(a.ok, true, a.why);
  assert.match(first.seen[1], /refund desk is open/, 'find brings it into the notes');
  assert.match(first.seen[2], /this page says:\n"""\n# Help\nThe refund desk is open from 10 to 12 on Tuesdays/);
  assert.deepEqual(a.data, { hours: '10 to 12' });
  const b = await go('When is the refund desk open?', '/big', actor([]), { trails });
  assert.equal(b.answer, 'from 10 to 12 on Tuesdays');
  assert.equal(b.spent.calls, 0, 'the second time the answer is read where it stood');
  assert.equal(b.url, `${site.url}/big`);
  assert.ok(first.seen[0].length < 9000, 'a big page stays small');
});

test('the same question on another page is answered from that page', async () => {
  const trails = fresh();
  const ask = (path, ai) => go('What does it cost?', path, ai, { trails });
  assert.equal((await ask('/product/123', actor(['done £10.00'], { answer: true }))).answer, '£10.00');
  const b = await ask('/product/456', actor([]));
  assert.equal(b.answer, '£99.00');
  assert.equal(b.spent.calls, 0);
  // From the start page nobody knows which product is meant. The old address must not be the answer.
  const ai = actor(['fail which product?']);
  const c = await ask('/', ai);
  assert.equal(c.ok, false);
  assert.equal(c.known, false);
  assert.match(ai.seen[0], /PAGE: Start/);
});

test('a value in an address is an input like any other', async () => {
  const trails = fresh();
  const price = (what, path, ai) => go(`What does the ${what} cost?`, path, ai, { trails });
  const a = await price('pot', '/product/pot', actor(['done £25.00'], { answer: true, vars: [{ name: 'item', value: 'pot' }] }));
  assert.equal(a.route.start, '/product/{item:url}');
  for (const from of ['/product/cup', '/']) {
    const b = await price('cup', from, actor([]));
    assert.equal(b.answer, '£9.00', from);
    assert.equal(b.spent.calls, 0);
  }
  // There is no page for this one, so the known way is no help.
  const ai = actor(['fail no such thing']);
  const c = await price('rocket', '/', ai);
  assert.equal(c.ok, false);
  assert.match(ai.seen[0], /PAGE: Start/);
});

test('an address that the task does not explain is not opened for other values', async () => {
  const trails = fresh();
  const price = (what, ai) => go(`What does the ${what} cost?`, '/', ai, { trails });
  await price('red bowl', actor(['open /product/123', 'done £10.00'], { answer: true, vars: [{ name: 'item', value: 'red bowl' }] }));
  assert.equal((await price('red bowl', actor([]))).answer, '£10.00', 'the same thing is at the same address');
  const ai = actor(['open /product/456', 'done £99.00']);
  assert.equal((await price('blue bowl', ai)).answer, '£99.00');
  assert.match(ai.seen[0], /A similar task was done here before.*opened \/product\/123/);

  // Here a step shows the value, so the way is known. Only the address in it is not.
  const note = (what, x) => go(`Note down the ${what} and tell me its price`, '/todo', x, { trails });
  await note('red bowl', actor(['type <New task> red bowl +enter\nopen /product/123', 'done £10.00'], { answer: true, vars: [{ name: 'item', value: 'red bowl' }] }));
  const other = actor(['open /product/456']);
  const b = await note('blue bowl', other);
  assert.match(other.seen[0], /typed "blue bowl"[\s\S]*the next step was: opened \/product\/123.*That was a choice for that day/);
  assert.equal(b.answer, '£99.00');
});

test('an error page is not where the way leads', async () => {
  const trails = fresh();
  const price = (what, ai) => go(`Open the page of the ${what}`, '/', ai, { trails });
  await price('bowl', actor(['open /product/bowl', 'done'], { vars: [{ name: 'item', value: 'bowl' }] }));
  assert.match((await price('cup', actor([]))).url, /product\/cup$/);
  const ai = actor(['fail there is no spoon']);
  assert.equal((await price('spoon', ai)).ok, false);
  assert.match(ai.seen[0], /PAGE: Start/, 'it went back before asking');
  assert.match(ai.seen[0], /That did not work now/);
});

test('three texts sent from one field are three steps', async () => {
  const trails = fresh();
  site.now.todo = [];
  const add = (list, ai) => go(`Add these tasks: ${list}`, '/todo', ai, { trails });
  const line = (x) => `type <New task> ${x} +enter`;
  const a = await add('buy milk, call Ana, water the plants', actor([[line('buy milk'), line('call Ana'), line('water the plants')].join('\n'), 'done'], { vars: [{ name: 'a', value: 'buy milk' }, { name: 'b', value: 'call Ana' }, { name: 'c', value: 'water the plants' }] }));
  assert.equal(a.route.steps.length, 3);
  const b = await add('pay rent, fix bike, read', actor([]));
  assert.equal(b.ok, true, b.why);
  assert.deepEqual(site.now.todo, ['buy milk', 'call Ana', 'water the plants', 'pay rent', 'fix bike', 'read']);
});

test('a tick box is not clicked twice', async () => {
  const trails = fresh();
  await go('Switch the newsletter on', '/set', actor(['click <Newsletter>', 'done']), { trails });
  assert.equal(site.now.tick, true);
  const b = await go('Switch the newsletter on', '/set', actor([]), { trails });
  assert.equal(b.ok, true, b.why);
  assert.equal(site.now.tick, true);
});

test('asks a person before something is deleted, also when only a message box says so', async () => {
  const asked = [];
  const no = await go('Remove the note Milk', '/notes', actor(['click <Trash Milk>', 'fail not allowed']), { confirm: async (q) => { asked.push(q.what); return false; } });
  assert.equal(no.ok, false);
  assert.deepEqual(asked, ['answer yes to "Delete this note for good?"']);
  assert.deepEqual(site.now.notes, ['Milk', 'Bread']);
  const yes = await go('Remove the note Milk', '/notes', actor(['click <Trash Milk>', 'done']), { confirm: async () => true });
  assert.equal(yes.ok, true, yes.why);
  assert.deepEqual(site.now.notes, ['Bread']);
});

test('comes back when a link leads to a forbidden website', async () => {
  const r = await go('Look at the partner', '/notes', actor(['click <Partner>', (t) => { assert.match(t, /not on the list of allowed websites.*so I went back/); assert.match(t, /PAGE: Notes/); return 'fail not allowed'; }]), { only: ['127.0.0.1'] });
  assert.equal(r.ok, false);
});

test('the strong AI takes over when the fast one is stuck, and has the last word on giving up', async () => {
  const fast = actor(['click <Does nothing>', 'click <Does nothing>', 'fail no idea']);
  const strong = actor(['click "Load prices"', 'done', 'done']);
  const r = await go('Show the prices', '/zoo', fast, { strong });
  assert.equal(r.ok, true, r.why);
  assert.equal(fast.asked, 2);
  assert.equal(strong.asked, 2);
  const g = await go('Fly to the moon', '/form', actor(['fail impossible']), { strong: actor(['fail there are no flights here']) });
  assert.equal(g.why, 'there are no flights here');
});

test('a check catches a task that is not finished', async () => {
  const ai = actor(['done', (t) => { assert.match(t, /something is missing: the table is not booked/); return 'type <Name> Bo\nclick "Book now"'; }, 'done Booked for Bo'], { check: [{ done: false, missing: 'the table is not booked' }] });
  const r = await go('Book a table for Bo', '/form', ai);
  assert.equal(r.ok, true, r.why);
  assert.match(r.url, /booked\?who=Bo/);
});

test('Enter in the middle of a form does not send it', async () => {
  const all = 'type <Name> Ada +enter\ntype <E-mail> ada@example.com +enter\nselect <Guests> 2 guests';
  const r = await go('Book a table for Ada and one more', '/form', actor([all, 'click "Book now"', 'done Booked']));
  assert.equal(r.ok, true, r.why);
  assert.match(r.url, /booked\?who=Ada&mail=ada%40example\.com&guests=2\+guests/);
  // On its own it still means what it says.
  assert.match((await go('Book for Ada', '/form', actor(['type <Name> Ada +enter', 'done Booked']))).url, /booked\?who=Ada/);
});

test('without a yes it ends, and no other AI looks for a way around that', async () => {
  const strong = actor([]);
  const seen = [];
  const ai = actor(['click "Pay now"', 'done']);
  const ask = ai.ask;
  ai.ask = async (q) => { if (!q.system.startsWith('You check')) return ask(q); seen.push(q); return { text: '', json: { done: false, missing: 'it is not paid', only_that: true }, in: 1, out: 1, cost: 0 }; };
  const r = await go('Pay what is in the cart', '/cart', ai, { strong, secrets: { pin: '4711' } });
  assert.deepEqual([r.ok, r.why, strong.asked], [false, 'this needs a yes from you: click "Pay now". It spends money', 0]);
  assert.match(seen[0].text, /SECRETS: \{\{pin\}\} is written here instead of the real one/);
  assert.match(seen[0].text, /NOT ALLOWED: click "Pay now"\. This spends money/);
  assert.ok(seen[0].schema.required.includes('only_that'));
  const tired = await go('Pay what is in the cart', '/cart', actor(['click "Pay now"', 'fail nobody has allowed it']), { strong });
  assert.deepEqual([tired.why, strong.asked], ['nobody has allowed it', 0]);
});

test('is not content when the check says no again and again', async () => {
  const no = { done: false, missing: 'four pots instead of one' };
  const r = await go('Put one tea pot in the cart', '/room', actor(['done', 'done', 'done']), { check: true, ai: actor(['done yes', 'done yes', 'done yes'], { check: [no, no, no] }) });
  assert.equal(r.ok, false);
  assert.match(r.why, /check does not agree: four pots/);
});

test('limits, questions and unreadable answers', async () => {
  assert.match((await go('x', '/form', actor(Array(9).fill('type <Name> a')), { maxSteps: 3 })).why, /after 3 steps/);
  assert.match((await go('x', '/form', actor(Array(9).fill('type <Name> a')), { maxCost: 0.0025 })).why, /limit of \$0.0025/);
  const q = await go('Book for my friend', '/form', actor(['ask What is the name of your friend?']));
  assert.equal(q.question, 'What is the name of your friend?');
  const a = await go('Book for my friend', '/form', actor(['ask What is the name of your friend?', (t) => { assert.match(t, /the person said: Zoe/); return 'done'; }]), { answer: async () => 'Zoe' });
  assert.equal(a.ok, true);
  const b = await go('x', '/form', actor(['Let me think about it.', (t) => { assert.match(t, /no command/); return 'done'; }]));
  assert.equal(b.ok, true);
  await assert.rejects(go('x', '/form', { model: 'm', ask: async () => { throw Object.assign(new Error('no key'), { final: true }); } }), /no key/);
});

test('who says stop gets it at once, whatever it is waiting for', async () => {
  const page = await browser.newPage();
  const stopped = async (path, ai, after) => {
    const ctl = new AbortController();
    let t0 = 0;
    const on = (e) => { if (e.type === after && !t0) setTimeout(() => { t0 = performance.now(); ctl.abort(); }, 150); };
    const r = await go('Book a table', path, ai, { page, signal: ctl.signal, on });
    assert.deepEqual([r.ok, r.why], [false, 'stopped']);
    assert.ok(performance.now() - t0 < 1500, `${path}: ${Math.round(performance.now() - t0)} ms`);
  };
  // A page that never comes, an AI that never answers, and a long wait that was asked for.
  await stopped('/silent', actor([]), 'open');
  await stopped('/form', { model: 'slow', ask: ({ signal }) => new Promise((_, no) => { signal.addEventListener('abort', () => no(signal.reason)); }) }, 'open');
  const ai = actor(['wait 9\nclick "Book now"']);
  await stopped('/form', ai, 'think');
  assert.equal(ai.asked, 1);
  // Nothing goes on behind our back, and the page still belongs to whoever gave it.
  await new Promise((ok) => { setTimeout(ok, 300); });
  assert.match((await page.where()).url, /\/form$/);
  assert.equal((await go('Book', '/form', actor(['type <Name> Bo\nclick <Book now>', 'done']), { page })).ok, true);
  const early = await go('Book', '/form', actor([]), { page, signal: AbortSignal.abort() });
  assert.equal(early.why, 'stopped');
  await page.close();
});

test('can show the AI something else than the notes', async () => {
  const seen = [];
  const ai = { model: 'fake', async ask({ system, text }) { seen.push([system, text]); return { text: seen.length === 1 ? 'click 1' : 'done ok', in: 1, out: 1, cost: 0, ms: 1 }; } };
  const r = await go('Open the form', '/', ai, { check: false, system: 'Read this list.', view: async (s) => ({ text: `LIST OF ${s.snap.nodes.filter((n) => n.k === 'control').length}`, whole: true }) });
  assert.equal(r.ok, true, r.why);
  assert.equal(seen[0][0], 'Read this list.');
  assert.match(seen[0][1], /LIST OF \d+$/);
  assert.match(r.trace.steps[0].view, /^LIST OF/);
});

test('Chrome also shows the AI a picture if something is painted on the page', async () => {
  const pictures = [];
  const ai = { model: 'fake', async ask({ images }) { pictures.push(images?.length || 0); return { text: 'done 12', in: 1, out: 1, cost: 0, ms: 1 }; } };
  for (const path of ['/chart', '/']) await go('What were the sales?', path, ai, { check: false });
  assert.deepEqual(pictures, [process.env.TEST_BROWSER === 'chrome' ? 1 : 0, 0]);
});

test('patterns do not swallow more than they should', () => {
  assert.deepEqual(fits('Search for {what}', 'search for green tea!', { what: 'tea' }), { what: 'green tea' });
  assert.equal(fits('Search for {what}', 'Search for tea and then buy the first one', { what: 'tea' }), null);
  assert.equal(fits('Search for {what}', 'Search the whole internet for tea', { what: 'tea' }), null);
});

test('a button without a name stays one in the memory', () => {
  const site = { host: 'x', used: {}, routes: [] };
  const print = { role: 'button', name: '', css: '#go', hints: 'icon-search', row: '', section: '', kind: 'control' };
  const route = new Trails('/nowhere').learn(site, { goal: 'Find hotels in Lisbon', start: '/', acts: [{ cmd: { verb: 'click', i: 5 }, ok: true, moved: true, print, url: 'https://a.b/', led: 'https://a.b/r' }], end: { url: 'https://a.b/r', title: '' }, answers: false, vars: [{ name: 'city', value: 'Lisbon' }] });
  assert.deepEqual([route.steps[0].print.name, route.end.title, route.fixed], ['', '', ['city']]);
});

test('small words and commas make no new task, values stay as they are', () => {
  const like = 'Log in as {name} with the password {pass}, then add {item} to the cart';
  assert.deepEqual(fits(like, 'Please log in as ana with password Secret, 1!, and add green tea to cart.', { name: 'bo', pass: 'x', item: 'tea' }), null, '"and" is not "then"');
  assert.deepEqual(fits(like, 'Please log in as ana with password S3cret!, then add green tea to cart.', { name: 'bo', pass: 'x', item: 'tea' }), { name: 'ana', pass: 'S3cret!', item: 'green tea' });
  assert.deepEqual(fits('Call {who} and write down what {who} said', 'Call Bo and write down what Bo said', { who: 'Ana' }), { who: 'Bo' });
  assert.equal(fits('Call {who} and write down what {who} said', 'Call Bo and write down what Ana said', { who: 'Ana' }), null);
});

test('addresses: what a task explains, and what only tracks visitors', () => {
  assert.equal(local('https://a.example/shop?utm_source=x&id=7&fbclid=1#top'), '/shop?id=7');
  assert.equal(local('https://a.example/#/orders'), '/#/orders');
  for (const [address, goal] of [['/', 'x'], ['/wiki/{city:under}', 'x'], ['https://en.wikipedia.org/wiki/Oslo', 'How old is Oslo?'], ['/search?q=green+tea&page=2', 'Find green tea'], ['/order/8842', 'Where is order 8842?']]) assert.equal(explained(address, goal), true, address);
  for (const [address, goal] of [['/product/8842', 'What does it cost?'], ['/wiki/Oslo', 'How old is the city?'], ['/order/{id}?item=17', 'Where is it?']]) assert.equal(explained(address, goal), false, address);
});
