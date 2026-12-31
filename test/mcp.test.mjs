import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, before, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';
import { ElicitRequestSchema } from '@modelcontextprotocol/sdk/types.js';
import { Server } from '../src/mcp.js';
import { Protocol } from '../src/protocol.js';
import { fakeAI, numbers } from './fake.mjs';
import { testSite } from './site.mjs';

const BIN = fileURLToPath(new URL('../bin/pacenote.js', import.meta.url));
let site;
let dir;
let brain;
let script = [];
const open = [];
before(async () => {
  brain = await fakeAI((q) => {
    if (q.system.startsWith('You check')) return '{"done":true,"missing":""}';
    if (q.system.startsWith('You turn one')) return '{"inputs":[],"answer":false}';
    if (q.system.startsWith('Put the result')) return '{"who":"Bo"}';
    const line = script.shift();
    if (!line) return { status: 404, message: 'the script is over' };
    return numbers(typeof line === 'function' ? line(q.text) : line, q.text);
  });
  [site, dir] = await Promise.all([testSite(), mkdtemp(join(tmpdir(), 'pacenote-mcp-'))]);
});
after(async () => { await Promise.all(open.map((c) => c.close())); await site.close(); await brain.close(); await rm(dir, { recursive: true, force: true }); });

/** Another AI program, with the official client. `allow` answers the questions to its person. */
async function program(memory, { allow, args = [] } = {}) {
  const client = new Client({ name: 'test', version: '1.0.0' }, { capabilities: allow ? { elicitation: {} } : {} });
  const asked = [];
  if (allow) client.setRequestHandler(ElicitRequestSchema, async (q) => { asked.push(q.params.message); return { action: 'accept', content: { allow: allow(q.params.message) } }; });
  await client.connect(new StdioClientTransport({ command: process.execPath, args: [BIN, 'mcp', '--browser', process.env.TEST_BROWSER || 'lightpanda', '--model', 'custom:fake', '--strong', 'none', ...args], env: { ...process.env, PACENOTE_HOME: join(dir, memory), PACENOTE_BASE_URL: `${brain.url}/v1` }, stderr: 'inherit' }));
  open.push(client);
  let last = '';
  return {
    client, asked,
    /** Calls browse; `<Name>` becomes a number, looked up in what was returned before. */
    async browse(text, more = {}) { const r = await client.callTool({ name: 'browse', arguments: { do: numbers(text, `\nPAGE:${last}`), ...more } }); const t = r.content[0].text; if (/\[\d+\]/.test(t)) last = t; return { text: t, bad: Boolean(r.isError) }; },
    async call(name, args, o) { const r = await client.callTool({ name, arguments: args }, undefined, o); return { text: r.content[0].text, bad: Boolean(r.isError) }; },
  };
}

test('introduces itself and its tools', async () => {
  const { client } = await program('a');
  assert.equal(client.getServerVersion().name, 'pacenote');
  const { tools } = await client.listTools();
  assert.deepEqual(tools.map((t) => t.name), ['browse', 'remember', 'do_task']);
  for (const t of tools) assert.equal(t.inputSchema.type, 'object');
  await client.ping();
});

test('browses, remembers the way, and another program walks it again', async () => {
  const p = await program('b');
  const a = await p.browse(`open ${site.url}/`, { task: 'Book a table for Ana Silva with 3 guests' });
  assert.match(a.text, /^- opened /);
  assert.match(a.text, /PAGE: Start/);
  assert.match(a.text, /The phone number is 555 0199/);
  assert.doesNotMatch(a.text, /KNOWN WAY/);
  const b = await p.browse('click <Form>\nnext: name');
  assert.match(b.text, /PAGE: Form/);
  const c = await p.browse('type <Name> Ana Silva\nselect <Guests> 3 guests\nclick <Book now>');
  assert.equal(c.bad, false);
  assert.match(c.text, /typed "Ana Silva" into "Name"[\s\S]*chose "3 guests"[\s\S]*clicked "Book now"[\s\S]*PAGE: Booked[\s\S]*who: Ana Silva/);
  const d = await p.call('remember', { inputs: { name: 'Ana Silva', guests: '3 guests' }, question: false });
  assert.match(d.text, /Remembered as "Book a table for \{name\} with \{guests\}"/);

  const other = await program('b');
  const e = await other.browse(`open ${site.url}/`, { task: 'Book a table for Bo Li with 2 guests' });
  assert.match(e.text, /KNOWN WAY: .*4 steps: clicked "Form", typed "Bo Li" into "Name", chose "2 guests" in "Guests", clicked "Book now"/);
  const f = await other.browse('repeat');
  assert.match(f.text, /walked to its end, and it ended on the same page as last time/);
  assert.match(f.text, /who: Bo Li[\s\S]*guests: 2 guests/);
});

test('a known question costs one call, also when the address is a part of the task or left out', async () => {
  const p = await program('k');
  const task = 'How much is the pot?';
  await p.browse(`open ${site.url}/product/pot`, { task: `${task} Begin at ${site.url}/product/pot` });
  const r = await p.call('remember', { inputs: { item: 'pot' }, question: true, answer: '£25.00' });
  assert.match(r.text, /Remembered as "How much is the \{item\}\?".*read at the same place/);
  for (const [start, words, right] of [['/product/pot', task, '£25.00'], ['/product/cup', 'How much is the cup?', '£9.00'], ['/', `Open ${site.url}/ and tell me: How much is the cup?`, '']]) {
    const a = await (await program('k')).browse(`open ${site.url}${start}\nrepeat`, { task: words });
    // Said in other words, so the other AI has to decide.
    if (!right) { assert.match(a.text, /KNOWN HERE:\n1\. "How much is the \{item\}\?", beginning at \/product\/\{item:url\}/); continue; }
    assert.match(a.text, new RegExp(`The answer, read from the page just now where it stood last time.*: ${right}`), start);
    assert.match(a.text, /To see its controls: look$/, 'the notes are not needed any more');
  }
  // Another product, and nothing in the task says which: the page of today counts.
  const q = await program('l');
  await q.browse(`open ${site.url}/product/123`, { task: 'What does it cost?' });
  await q.call('remember', { inputs: {}, question: true, answer: '£10.00' });
  assert.match((await q.browse(`open ${site.url}/product/456\nrepeat`, { task: 'What does it cost?' })).text, /: £99\.00/);
  const lost = await q.browse(`open ${site.url}/\nrepeat`, { task: 'What does it cost?' });
  assert.match(lost.text, /PAGE: Start/);
  assert.doesNotMatch(lost.text, /£/);
});

test('another AI can pick the way itself, and the words of today are kept', async () => {
  const p = await program('m');
  await p.browse(`open ${site.url}/form`, { task: 'Book a table for Ana Silva with 3 guests' });
  await p.browse('type <Name> Ana Silva\nselect <Guests> 3 guests\nclick <Book now>');
  await p.call('remember', { inputs: { name: 'Ana Silva', guests: '3 guests' }, question: false });
  const words = 'We are 2 guests and need a table, please book it for Bo Li';
  const a = await p.browse(`open ${site.url}/form\nrepeat`, { task: words });
  assert.match(a.text, /KNOWN HERE:\n1\. "Book a table for \{name\} with \{guests\}"/);
  assert.match((await p.browse('repeat 1 name=Bo Li')).text, /Say also what to use for: guests=/);
  assert.match((await p.browse('repeat 1 name=Bo Li; guests=2 guests')).text, /walked to its end[\s\S]*who: Bo Li[\s\S]*guests: 2 guests/);
  // The same words again, with other values, are now known at once.
  const b = await (await program('m')).browse(`open ${site.url}/form\nrepeat`, { task: 'We are 1 guest and need a table, please book it for Cy' });
  assert.match(b.text, /walked to its end[\s\S]*who: Cy/);
});

test('a new row is shown with its tick box', async () => {
  const p = await program('n');
  const field = /\[(\d+)\] field New task/.exec((await p.browse(`open ${site.url}/todo`, { task: 'Add tea and tick it' })).text)[1];
  await p.browse(`type ${field} Milk +enter`);
  assert.match((await p.browse(`type ${field} Tea +enter`)).text, /NEW ON THE PAGE:\n# To do\n- \[\d+\] checkbox Done · Tea$/);
});

test('sends only what is new after an action, and says so when nothing happened', async () => {
  const p = await program('c');
  const a = await p.browse(`open ${site.url}/zoo`);
  assert.match(a.text, /Strict field/);
  const b = await p.browse('type <City> Li');
  assert.match(b.text, /NEW ON THE PAGE:[\s\S]*Lisbon, Portugal/);
  assert.doesNotMatch(b.text, /Strict field/);
  const c = await p.browse('click "Does nothing"\nclick "Load prices"');
  assert.match(c.text, /nothing/i);
  assert.match(c.text, /Not carried out, because of what happened before: clicked "Load prices"/);
  const d = await p.browse('look');
  assert.match(d.text, /PAGE: Zoo/);
  const e = await p.browse('click 9999');
  assert.equal(e.bad, true);
});

test('finds and reads on a big page', async () => {
  const p = await program('d');
  const a = await p.browse(`open ${site.url}/big`, { task: 'When is the refund desk open?' });
  assert.match(a.text, /\(shortened\)/);
  assert.match((await p.browse('find refund')).text, /Refund form/);
  const text = await p.browse('read When is the refund desk open?');
  assert.match(text.text, /open from 10 to 12 on Tuesdays/);
  assert.doesNotMatch(text.text, /\[\d+\]/, 'after reading only the text');
  const r = await p.call('remember', { inputs: {}, question: true });
  assert.match(r.text, /Remembered/);
});

test('several tabs at the same time', async () => {
  const p = await program('e');
  const [a, b] = await Promise.all([p.call('browse', { do: `open ${site.url}/form`, tab: 'one' }), p.call('browse', { do: `open ${site.url}/shop`, tab: 'two' })]);
  assert.match(a.text, /PAGE: Form/);
  assert.match(b.text, /PAGE: Shop/);
  assert.match((await p.call('browse', { do: 'look', tab: 'one' })).text, /PAGE: Form/);
});

test('asks the person before paying, and does not pay when nobody can be asked', async () => {
  site.reset();
  const yes = await program('f', { allow: () => true });
  await yes.browse(`open ${site.url}/cart`);
  assert.match((await yes.browse('click <Pay now>')).text, /Thank you/);
  assert.equal(yes.asked.length, 1);
  assert.match(yes.asked[0], /Pay now/);
  const no = await program('g', { allow: () => false });
  await no.browse(`open ${site.url}/cart`);
  const r = await no.browse('click <Pay now>');
  assert.equal(r.bad, true);
  assert.doesNotMatch(r.text, /Thank you/);
  const silent = await program('h');
  await silent.browse(`open ${site.url}/cart`);
  const alone = await silent.browse('click <Pay now>');
  assert.equal(alone.bad, true);
  assert.match(alone.text, /nobody has allowed that\. Tell the person\..*--yes/);
  assert.equal(site.seen.filter((x) => x === 'POST /paid').length, 1);
});

test('a question that nobody answers does not wait for ever', async () => {
  const sent = [];
  const server = new Protocol((m) => sent.push(m), { name: 'a', title: 'A', version: '1', instructions: '' });
  const no = (n) => assert.deepEqual([sent.at(-1).method, sent.at(-1).params.requestId], ['notifications/cancelled', `ask-${n}`]);
  assert.equal(await server.ask('Pay?', {}, { ms: 20 }), undefined);
  no(1);
  const ctl = new AbortController();
  setTimeout(() => ctl.abort(), 20);
  assert.equal(await server.ask('Pay?', {}, { signal: ctl.signal }), undefined);
  no(2);
  assert.equal(await server.ask('Pay?', {}, { signal: ctl.signal }), undefined);
  assert.equal(sent.length, 4, 'a call that is over asks nothing');
  const answer = server.ask('Pay?', {});
  await server.receive({ jsonrpc: '2.0', id: 'ask-3', result: { action: 'accept', content: { allow: true } } });
  assert.deepEqual(await answer, { action: 'accept', content: { allow: true } });
});

test('types a secret only on the website the person has named', async () => {
  process.env.TEST_SECRET = 'hunter2222';
  const tied = await program('s', { args: ['--secret', `pass=TEST_SECRET@${new URL(site.url).hostname}`] });
  await tied.browse(`open ${site.url}/form`);
  const r = await tied.browse('type <Name> {{pass}}');
  assert.equal(r.bad, false);
  assert.ok(!r.text.includes('hunter2222'));
  // The other AI chose where this task began. That does not make it the right website.
  const loose = await program('t', { args: ['--secret', 'pass=TEST_SECRET'] });
  await loose.browse(`open ${site.url}/form`);
  assert.match((await loose.browse('type <Name> {{pass}}')).text, /nobody has said to which website \{\{pass\}\} belongs/);
});

test('hands over a whole task, with progress, a schema and a report', async () => {
  const file = join(dir, 'report.html');
  const p = await program('i', { args: ['--report', file] });
  script = ['click <Form>', 'type <Name> Bo\nclick <Book now>', 'done Booked for Bo'];
  const steps = [];
  const r = await p.call('do_task', { task: 'Book a table for Bo', start: site.url, schema: { type: 'object' } }, { onprogress: (x) => steps.push(x.message) });
  assert.equal(r.bad, false, r.text);
  assert.match(r.text, /^\{"who":"Bo"\}/);
  assert.ok(steps.some((x) => /typed "Bo"/.test(x)), steps.join('; '));
  assert.match(await readFile(file, 'utf8'), /Book a table for Bo/);
  script = ['fail there is no such thing'];
  const f = await p.call('do_task', { task: 'Buy a rocket', start: site.url });
  assert.equal(f.bad, true);
  assert.match(f.text, /Not done: there is no such thing/);
});

test('wrong use gets a helpful answer', async () => {
  const p = await program('j');
  assert.match((await p.browse('click 3')).text, /No page is open yet/);
  assert.match((await p.browse('hello there')).text, /no command/);
  assert.match((await p.call('browse', {})).text, /^Something is missing: `do` \(The commands, one per line\)$/);
  assert.match((await p.call('remember', { inputs: {}, question: false })).text, /no task to remember/);
  await assert.rejects(p.client.callTool({ name: 'nothing', arguments: {} }), /unknown tool/);
});

/** The server without another program around it, so that the test can get at its browser. */
function inside(o) {
  let id = 0;
  const waiting = new Map();
  const server = new Server({ engine: process.env.TEST_BROWSER || 'lightpanda', trails: false, send: (m) => waiting.get(m.id)?.(m.result.content[0].text), ...o });
  return { server, browse: (text, task) => new Promise((ok) => { waiting.set(++id, ok); server.receive({ id, method: 'tools/call', params: { name: 'browse', arguments: { do: text, task } } }); }) };
}
const until = async (f) => { for (let i = 0; !f() && i < 200; i++) await new Promise((ok) => { setTimeout(ok, 20); }); assert.ok(f()); };

test('a browser that has ended is started again, and the task is not forgotten', async () => {
  const { server, browse } = inside();
  try {
    assert.match(await browse(`open ${site.url}/form`, 'Book a table for Ana'), /PAGE: Form/);
    const old = await server.starting;
    process.kill(old.pid, 'SIGKILL');
    await until(() => old.gone);
    assert.match(await browse('look'), /^The page is gone: .* Begin again with: open https/);
    assert.match(await browse(`open ${site.url}/form`), /PAGE: Form/);
    assert.equal((await server.tabs.get('')).s.goal, 'Book a table for Ana');
    assert.notEqual((await server.starting).pid, old.pid);
  } finally { await server.close(); }
});

test('a browser that nobody uses for a long time is closed', async () => {
  const { server, browse } = inside({ idle: 100 });
  try {
    await browse(`open ${site.url}/form`);
    const old = await server.starting;
    await until(() => old.gone);
    assert.match(await browse('look'), /^The page is gone/);
    assert.match(await browse(`open ${site.url}/shop\nlook`), /PAGE: Shop/);
  } finally { await server.close(); }
});

test('a program that is killed leaves no browser behind', { skip: process.platform === 'win32' }, async () => {
  const code = `import { Browser } from ${JSON.stringify(new URL('../src/index.js', import.meta.url).href)}; const b = await Browser.launch({ browser: process.env.TEST_BROWSER || 'lightpanda' }); console.log(b.pid); setInterval(() => {}, 1000);`;
  const child = spawn(process.execPath, ['--input-type=module', '-e', code], { stdio: ['ignore', 'pipe', 'inherit'] });
  const pid = await new Promise((ok) => { child.stdout.once('data', (d) => ok(Number(d))); });
  const alive = () => { try { process.kill(pid, 0); return true; } catch { return false; } };
  assert.equal(alive(), true);
  child.kill('SIGKILL');
  for (let i = 0; alive() && i < 100; i++) await new Promise((ok) => { setTimeout(ok, 30); });
  assert.equal(alive(), false);
});
