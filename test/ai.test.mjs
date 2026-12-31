import assert from 'node:assert/strict';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, before, test } from 'node:test';
import { fakeAI } from './fake.mjs';

let server;
let next = [];
let ai;
before(async () => {
  server = await fakeAI(() => (next.length ? next.shift() : 'ok'));
  Object.assign(process.env, { ANTHROPIC_BASE_URL: server.url, ANTHROPIC_API_KEY: 'test-key', PACENOTE_BASE_URL: `${server.url}/v1`, PACENOTE_API_KEY: 'other-key', OLLAMA_HOST: server.url, OPENAI_API_KEY: '' });
  ai = await import('../src/ai.js');
});
after(() => server.close());

test('Claude: text, tokens, cost, and the settings that are sent', async () => {
  next = ['click 12\nnext: price'];
  const claude = ai.makeAI('claude-haiku-5-5');
  const a = await claude.ask({ system: 'rules', text: 'page', images: [Buffer.from('png')] });
  assert.equal(a.text, 'click 12\nnext: price');
  assert.deepEqual([a.in, a.cached, a.out], [150, 50, 9]);
  assert.ok(Math.abs(a.cost - (100 * 0.1 + 50 * 0.01 + 9 * 0.5) / 1e6) < 1e-12);
  assert.equal(claude.total.calls, 1);
  const q = server.seen.at(-1);
  assert.match(q.headers.authorization || q.headers['x-api-key'], /test-key/);
  assert.equal(q.images, 1);
  assert.deepEqual(q.body.output_config, { effort: 'low' });
  assert.equal(q.body.system[0].cache_control.type, 'ephemeral');
  assert.equal(q.body.fallbacks, undefined, 'Haiku has no other model to fall back to');
  for (const k of ['temperature', 'top_p', 'thinking', 'tool_choice']) assert.equal(k in q.body, false);
  await claude.ask({ system: 's', text: 't', effort: undefined });
  assert.deepEqual(server.seen.at(-1).body.output_config, { effort: 'low' }, 'nothing said is not the same as a setting of its own');
});

test('Claude: JSON by a schema, and a second model if the first one declines', async () => {
  next = ['{"done":true,"missing":""}'];
  const schema = { type: 'object', properties: { done: { type: 'boolean' }, missing: { type: 'string' } }, required: ['done', 'missing'], additionalProperties: false };
  const a = await ai.makeAI('claude-opus-5-6').ask({ system: 's', text: 't', schema, effort: 'medium' });
  assert.deepEqual(a.json, { done: true, missing: '' });
  const q = server.seen.at(-1);
  assert.equal(q.body.fallbacks, 'default');
  assert.match(q.headers['anthropic-beta'], /server-side-fallback/);
  assert.deepEqual(q.body.output_config, { effort: 'medium', format: { type: 'json_schema', schema } });
});

test('Claude: an answer that does not fit the schema is asked for again, a refusal is not', async () => {
  next = [{ stop: 'schema_enforcement_failed', text: '{"do' }, '{"a":1}'];
  const before = server.seen.length;
  assert.deepEqual((await ai.makeAI('claude-haiku-5-5').ask({ system: 's', text: 't', schema: { type: 'object' } })).json, { a: 1 });
  assert.equal(server.seen.length - before, 2);
  next = [{ stop: 'refusal' }];
  await assert.rejects(ai.makeAI('claude-haiku-5-5').ask({ system: 's', text: 't' }), (e) => e.final && /declined/.test(e.message));
  next = [{ status: 401, type: 'authentication_error', message: 'invalid x-api-key' }];
  await assert.rejects(ai.makeAI('claude-haiku-5-5').ask({ system: 's', text: 't' }), (e) => e.final && /ant auth login/.test(e.message));
});

test('Claude through the command of Claude Code: nothing is added that makes a question cost more', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'pacenote-ai-'));
  const was = { PATH: process.env.PATH, PACENOTE_HOME: process.env.PACENOTE_HOME };
  try {
    writeFileSync(join(dir, 'claude'), `#!${process.execPath}
      const [, , ...a] = process.argv;
      const after = (x) => a[a.indexOf(x) + 1];
      let text = '';
      process.stdin.on('data', (d) => { text += d; }).on('end', () => console.log(JSON.stringify({
        result: [after('--model'), after('--effort'), after('--system-prompt'), text, process.env.DISABLE_PROMPT_CACHING, process.env.CLAUDE_CODE_DISABLE_TERMINAL_TITLE].join('|'),
        usage: { input_tokens: 90, cache_read_input_tokens: 10, output_tokens: 5 }, total_cost_usd: 0.25 })));
    `, { mode: 0o755 });
    Object.assign(process.env, { PATH: dir, PACENOTE_HOME: dir });
    const a = await ai.makeAI('claude-haiku-5-5', { via: 'cli' }).ask({ system: 'rules', text: 'page', effort: undefined });
    assert.deepEqual([a.text, a.in, a.cached, a.out, a.cost], ['claude-haiku-5-5|low|rules|page|1|1', 100, 10, 5, 0.25]);
  } finally {
    for (const [k, v] of Object.entries(was)) if (v === undefined) delete process.env[k]; else process.env[k] = v;
    rmSync(dir, { recursive: true, force: true });
  }
});

test('the OpenAI style of server: custom, Ollama, and a missing key', async () => {
  next = ['<think>hm, let me see</think>\nclick 3'];
  const a = await ai.makeAI('custom:my-model').ask({ system: 'rules', text: 'page', images: [Buffer.from('x')] });
  assert.equal(a.text, 'click 3');
  assert.deepEqual([a.in, a.cached, a.out, a.cost], [120, 20, 7, 0]);
  assert.equal(server.seen.at(-1).headers.authorization, 'Bearer other-key');
  assert.equal(server.seen.at(-1).images, 1);
  next = ['Sure! ```json\n{"route": 2}\n```'];
  assert.deepEqual((await ai.makeAI('ollama:qwen').ask({ system: 's', text: 't', schema: { type: 'object' } })).json, { route: 2 });
  assert.equal(server.seen.at(-1).headers.authorization, undefined);
  await assert.rejects(ai.makeAI('openai:gpt').ask({ system: 's', text: 't' }), (e) => e.final && /OPENAI_API_KEY/.test(e.message));
});

test('knows which AIs can be asked, and which ones still need a key', () => {
  assert.deepEqual(['claude-opus-5-6', 'custom:m', 'ollama:qwen', 'openai:gpt'].map(ai.usable), [true, true, true, false]);
  process.env.OPENAI_API_KEY = 'x';
  assert.equal(ai.usable('openai:gpt'), true);
  process.env.OPENAI_API_KEY = '';
});

test('a busy server is asked again, a wrong question is not', async () => {
  next = [{ status: 503, message: 'busy' }, 'fine'];
  assert.equal((await ai.makeAI('custom:m').ask({ system: 's', text: 't' })).text, 'fine');
  next = [{ status: 404, message: 'no such model' }, 'never'];
  await assert.rejects(ai.makeAI('custom:m').ask({ system: 's', text: 't' }), (e) => e.final && /no such model/.test(e.message));
  next = [];
});

test('does not wait forever for an answer that never comes', async () => {
  next = [null, null, null];
  const t = Date.now();
  await assert.rejects(ai.makeAI('ollama:slow', { patience: 150 }).ask({ system: 's', text: 't' }), /ollama:slow did not answer within 0 seconds/);
  assert.ok(Date.now() - t < 4000);
  next = [];
});

test('stops when it is told to', async () => {
  const ctl = new AbortController();
  ctl.abort();
  await assert.rejects(ai.makeAI('custom:m').ask({ system: 's', text: 't', signal: ctl.signal }));
});
