import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { chmod, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, before, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { findChrome } from '../src/engine.js';
import { fakeAI, numbers } from './fake.mjs';
import { testSite } from './site.mjs';

const BIN = fileURLToPath(new URL('../bin/pacenote.js', import.meta.url));
let site;
let brain;
let dir;
let env;
before(async () => {
  [site, dir] = await Promise.all([testSite(), mkdtemp(join(tmpdir(), 'pacenote-cli-'))]);
  brain = await fakeAI((q) => {
    const name = /for (\w+)/.exec(/TASK: (.*)/.exec(q.text)?.[1] || '')?.[1];
    if (q.system.startsWith('You check')) return '{"done":true,"missing":""}';
    if (q.system.startsWith('You turn one')) return JSON.stringify({ inputs: name ? [{ name: 'name', value: name }] : [], answer: !name });
    if (q.system.startsWith('Put the result')) return '{"phone":"555 0199"}';
    if (q.system.startsWith('You get a task and the text')) return /555 0199/.exec(q.text)?.[0] || 'NOT FOUND';
    if (/TASK: Pay/.test(q.text)) return numbers('click <Pay now>', q.text);
    if (/TASK: .*phone number/.test(q.text)) return 'done 555 0199';
    if (/PAGE: Booked/.test(q.text)) return 'done Booked';
    if (/TASK: Sign in/.test(q.text)) return /typed/.test(q.text) ? 'done' : numbers('type <Name> {{pin}}', q.text);
    if (name && /PAGE: Start/.test(q.text)) return numbers('click <Form>', q.text);
    return name ? numbers(`type <Name> ${name}\nclick <Book now>`, q.text) : 'fail I do not know how';
  });
  env = { ...process.env, PACENOTE_HOME: join(dir, 'home'), PACENOTE_BASE_URL: `${brain.url}/v1`, PACENOTE_FAST_MODEL: 'custom:fake', PIN: '4711', NO_COLOR: '1' };
});
after(async () => { await site.close(); await brain.close(); await rm(dir, { recursive: true, force: true }); });

const pacenote = (args, input, other = {}) => new Promise((ok) => {
  const c = spawn(process.execPath, [BIN, ...args], { env: { ...env, ...other }, stdio: ['pipe', 'pipe', 'pipe'] });
  let out = '';
  let err = '';
  c.stdout.on('data', (d) => { out += d; });
  c.stderr.on('data', (d) => { err += d; });
  c.on('close', (code) => ok({ code, out, err }));
  c.stdin.end(input || '');
});
const more = ['--strong', 'none', '--browser', process.env.TEST_BROWSER || 'lightpanda'];

test('help, version and wrong use', async () => {
  const [a, b, c, d, e, f] = await Promise.all([pacenote([]), pacenote(['--version']), pacenote(['--wrong']), pacenote(['do something']), pacenote(['x', '--start', 'a.com', '--steps', 'many']), pacenote(['x', '--start', 'a.com', '--secret', 'pin=NOT_THERE'])]);
  assert.match(a.out, /pacenote "<task>" --start/);
  assert.match(b.out, /^\d+\.\d+\.\d+\n$/);
  assert.deepEqual([a.code, b.code, c.code, d.code, e.code, f.code], [0, 0, 2, 2, 2, 2]);
  assert.match(d.err, /Add --start/);
  assert.match(e.err, /--steps needs a number/);
  assert.match(f.err, /NOT_THERE is empty/);
});

test('answers on stdout and everything else on stderr', async () => {
  const r = await pacenote(['What is the phone number?', '--start', site.url, ...more]);
  assert.equal(r.code, 0, r.err);
  assert.equal(r.out, '555 0199\n');
  assert.match(r.err, /AI call/);
  const schema = join(dir, 'schema.json');
  await writeFile(schema, '{"type":"object"}');
  const j = await pacenote(['What is the phone number?', '--start', site.url, '--schema', schema, '--quiet', ...more]);
  assert.deepEqual(JSON.parse(j.out), { phone: '555 0199' });
  assert.equal(j.err, '');
  const n = await pacenote(['Fly to the moon', '--start', site.url, ...more]);
  assert.equal(n.code, 1);
  assert.equal(n.out, '');
  assert.match(n.err, /Not done: I do not know how/);
});

test('gets along with one AI of your own, without Claude', async () => {
  const alone = { PATH: '/usr/bin:/bin', XDG_CONFIG_HOME: join(dir, 'nothing'), ANTHROPIC_API_KEY: '', ANTHROPIC_AUTH_TOKEN: '', ANTHROPIC_PROFILE: '' };
  const n = await pacenote(['Fly to the moon', '--start', site.url, '--browser', process.env.TEST_BROWSER || 'lightpanda'], '', alone);
  assert.match(n.err, /Not done: I do not know how/);
  const none = await pacenote(['doctor'], '', { ...alone, PACENOTE_FAST_MODEL: '' });
  assert.match(none.out, /No AI yet/);
});

test('where Lightpanda does not start, doctor says why and Chrome does the work', async () => {
  const bad = join(dir, 'lightpanda');
  await writeFile(bad, '#!/bin/sh\necho "a library is too old" >&2\nexit 1\n');
  await chmod(bad, 0o755);
  const here = { PACENOTE_BROWSER: bad, PACENOTE_ENGINE: '' };
  const [told, open, named] = await Promise.all([pacenote(['doctor'], '', { ...here, CHROME_PATH: process.execPath }), pacenote(['notes', site.url], '', here), pacenote(['notes', site.url, '--browser', 'lightpanda'], '', here)]);
  assert.match(told.out, /✓ Lightpanda at .* does not start: a library is too old\n {2}So Chrome does the work/);
  assert.match(open.err, findChrome() ? /did not start\. a library is too old\. Chrome is used instead\./ : /did not start\. a library is too old/);
  assert.equal(open.code, findChrome() ? 0 : 1);
  assert.match(open.out, findChrome() ? /555 0199/ : /^$/);
  assert.deepEqual([named.code, named.out], [1, '']);
  assert.match(named.err, /did not start\. a library is too old\s*$/);
});

test('learns, lists, exports and forgets a way', async () => {
  const file = join(dir, 'r.html');
  const a = await pacenote(['Book a table for Ana', '--start', `${site.url}/form`, '--json', '--report', file, ...more]);
  assert.equal(a.code, 0, a.err);
  assert.equal(JSON.parse(a.out).route, 'Book a table for {name}');
  assert.match(await readFile(file, 'utf8'), /Book a table for Ana/);
  const b = await pacenote(['Book a table for Bo', '--start', `${site.url}/form`, ...more]);
  assert.match(b.err, /0 AI calls.*the way was known/);
  const place = new URL(site.url).host;
  assert.match((await pacenote(['routes'])).out, /1 {2}Book a table for \{name\}/);
  assert.match((await pacenote(['routes', place, '1'])).out, /1\. typed "\{name\}" into "Name"\n {2}2\. clicked "Book now"/);
  assert.match((await pacenote(['routes', place, '1', '--playwright'])).out, /export async function bookATableFor/);
  assert.match((await pacenote(['routes', 'forget', place, '1'])).out, /Forgot 1 way/);
  assert.doesNotMatch((await pacenote(['routes'])).out, /Book a table/);
  assert.equal((await pacenote(['routes', 'nowhere.example'])).code, 2);
});

test('a batch from a file, one line of JSON per task', async () => {
  const file = join(dir, 'jobs.txt');
  await writeFile(file, `Book a table for Cy\n{"task":"Book a table for Di","start":"${site.url}/form"}\nWhat is the phone number?\n`);
  const r = await pacenote(['batch', file, '--start', `${site.url}/`, '--parallel', '2', ...more]);
  const lines = r.out.trim().split('\n').map((l) => JSON.parse(l));
  assert.equal(lines.length, 3);
  assert.equal(lines.find((l) => /phone/.test(l.task)).answer, '555 0199');
  assert.equal(lines.find((l) => /Di/.test(l.task)).ok, true);
  assert.match(r.err, /of 3 done/);
  assert.equal((await pacenote(['batch', file])).code, 2);
});

test('without a person nothing is paid, unless --yes', async () => {
  site.reset();
  const a = await pacenote(['Pay the cart', '--start', `${site.url}/cart`, '--steps', '3', ...more]);
  assert.equal(a.code, 1);
  assert.ok(!site.seen.includes('POST /paid'));
  await pacenote(['Pay the cart', '--start', `${site.url}/cart`, '--steps', '1', '--yes', ...more]);
  assert.ok(site.seen.includes('POST /paid'));
});

test('a secret never reaches the AI, the output or the replay', async () => {
  const file = join(dir, 's.html');
  const n = brain.seen.length;
  const r = await pacenote(['Sign in', '--start', `${site.url}/form`, '--secret', 'pin=PIN', '--json', '--report', file, ...more]);
  assert.equal(r.code, 0, r.err);
  assert.match(r.err, /typed "\{\{pin\}\}" into "Name"/);
  for (const text of [r.out, r.err, await readFile(file, 'utf8'), JSON.stringify(brain.seen.slice(n).map((q) => q.body))]) assert.doesNotMatch(text, /4711/);
});

test('notes and read', async () => {
  const a = await pacenote(['notes', `${site.url}/form`, ...more]);
  assert.match(a.out, /^PAGE: Form .*\n[\s\S]*field Name[\s\S]*\d+ of \d+ controls/);
  const b = await pacenote(['read', `${site.url}/big`, 'When is the refund desk open?', '--budget', '60', ...more]);
  assert.match(b.out, /from 10 to 12 on Tuesdays/);
});
