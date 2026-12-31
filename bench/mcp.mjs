/**
 * The same AI, the same tasks, two browsers to work with: the MCP server of Playwright and
 * the one of Pacenote. The tasks are those of live.mjs, on real websites, checked against an
 * official source of the same day.
 *
 *   node bench/mcp.mjs [--model claude-sonnet-5-6] [--parallel 5] [--only name,name] [--out mcp.jsonl]
 *
 * Needs the command `claude` (Claude Code), Chrome, and Playwright's server:
 *   npm install --no-save @playwright/mcp      or --playwright <path of its cli.js>
 *
 * The AI gets nothing but the browser tools and one sentence of instructions. Pacenote does
 * every task twice, because its server tells the AI to have a good way remembered.
 * In the arm `handover` the AI may only pass the whole task on to the small AI inside Pacenote
 * (`do_task`). What the small AI costs is added.
 */
import { spawn } from 'node:child_process';
import { appendFileSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { TASKS } from './live.mjs';

const { values: o } = parseArgs({ options: {
  model: { type: 'string', default: 'claude-sonnet-5-6' }, parallel: { type: 'string', default: '5' }, only: { type: 'string' }, out: { type: 'string', default: 'mcp.jsonl' }, minutes: { type: 'string', default: '5' },
  playwright: { type: 'string', default: 'node_modules/@playwright/mcp/cli.js' }, arms: { type: 'string', default: 'playwright,pacenote,handover' },
} });
const here = fileURLToPath(new URL('..', import.meta.url));
// An empty folder to start in and a fresh memory, both among the temporary files of the system.
const empty = mkdtempSync(join(tmpdir(), 'pacenote-mcp-'));
const memory = mkdtempSync(join(tmpdir(), 'pacenote-mcp-'));
const SERVER = {
  playwright: () => ({ command: 'node', args: [resolve(o.playwright), '--headless', '--isolated'] }),
  // A home for every task, so that no task learns from another one.
  pacenote: (t) => ({ command: 'node', args: [join(here, 'bin/pacenote.js'), 'mcp'], env: { PACENOTE_HOME: join(memory, t.name), ...(process.env.PACENOTE_BROWSER ? { PACENOTE_BROWSER: process.env.PACENOTE_BROWSER } : {}) } }),
};
SERVER.handover = (t) => SERVER.pacenote({ name: `${t.name}-handover` });
const SYSTEM = 'You do tasks on the web for a person with the browser tools you have. When you are done, answer in one short sentence.';

/** One task with one browser. */
function one(arm, t) {
  const args = ['-p', '--model', o.model, '--tools', '', '--setting-sources', '', '--no-session-persistence', '--disable-slash-commands', '--system-prompt', SYSTEM, '--output-format', 'stream-json', '--verbose',
    '--strict-mcp-config', '--mcp-config', JSON.stringify({ mcpServers: { web: SERVER[arm](t) } }), '--allowedTools', 'mcp__web', '--disallowedTools', ...(arm === 'handover' ? ['mcp__web__browse', 'mcp__web__remember'] : ['mcp__web__do_task'])];
  const t0 = Date.now();
  return new Promise((ok) => {
    const child = spawn('claude', args, { cwd: empty, stdio: ['pipe', 'pipe', 'ignore'], signal: AbortSignal.timeout(Number(o.minutes) * 60000) });
    let out = '';
    child.stdout.on('data', (d) => { out += d; });
    child.on('error', () => {});
    child.on('close', () => {
      const lines = out.split('\n').filter(Boolean).flatMap((l) => { try { return [JSON.parse(l)]; } catch { return []; } });
      const end = lines.find((l) => l.type === 'result');
      const tools = lines.filter((l) => l.type === 'assistant').flatMap((l) => l.message.content.filter((c) => c.type === 'tool_use').map((c) => c.name.replace(/^mcp__web__/, '')));
      const u = end?.usage || {};
      const small = lines.filter((l) => l.type === 'user').flatMap((l) => [l.message.content].flat()).filter((c) => c.type === 'tool_result').map((c) => /\(\d+ rounds, [^$)]*\$([\d.]+)/.exec(JSON.stringify(c.content))?.[1]).reduce((a, x) => a + Number(x || 0), 0);
      ok({ answer: end?.is_error ? '' : end?.result || '', why: end ? '' : 'no answer in time', in: (u.input_tokens || 0) + (u.cache_read_input_tokens || 0) + (u.cache_creation_input_tokens || 0), out: u.output_tokens || 0, cost: (end?.total_cost_usd || 0) + small, small, tools, ms: Date.now() - t0 });
    });
    child.stdin.end(`${t.task}\nBegin at ${t.start}`);
  });
}

const tasks = TASKS.filter((t) => !o.only || o.only.split(',').includes(t.name));
// Both browsers take turns, so that a slow minute hits both of them.
const queue = tasks.flatMap((t) => o.arms.split(',').map((arm) => ({ arm, t })));
const all = [];
await Promise.all(Array.from({ length: Number(o.parallel) }, async () => {
  for (let job = queue.shift(); job; job = queue.shift()) {
    const { arm, t } = job;
    for (let time = 1; time <= (arm === 'playwright' ? 1 : 2); time++) {
      const r = await one(arm, t);
      const [right, truth] = r.answer ? await t.check(r.answer).catch((e) => [null, e.message]) : [false, ''];
      const row = { arm, time, name: t.name, right, truth, ...r };
      all.push(row);
      appendFileSync(o.out, `${JSON.stringify(row)}\n`);
      console.log(`${right ? 'right' : 'WRONG'} ${arm.padEnd(10)} ${t.name.padEnd(11)} #${time} ${(r.ms / 1000).toFixed(0).padStart(4)} s ${String(r.tools.length).padStart(3)} uses ${String(r.in).padStart(8)} in ${String(r.out).padStart(5)} out  $${r.cost.toFixed(4)}  ${(r.answer || r.why).replace(/\s+/g, ' ').slice(0, 90)}${right ? '' : `   [should be: ${truth}]`}`);
    }
  }
}));

console.log('\n| browser | right | tokens read | tokens written | uses of the browser | seconds | $ per task |\n|---|---|---|---|---|---|---|');
for (const [arm, time] of [['playwright', 1], ['pacenote', 1], ['pacenote', 2], ['handover', 1], ['handover', 2]]) {
  const l = all.filter((x) => x.arm === arm && x.time === time);
  if (!l.length) continue;
  const mean = (f) => l.reduce((a, x) => a + f(x), 0) / l.length;
  console.log(`| ${arm}${time > 1 ? ', second time' : ''} | ${l.filter((x) => x.right).length} of ${l.length} | ${Math.round(mean((x) => x.in)).toLocaleString('en-US')} | ${Math.round(mean((x) => x.out)).toLocaleString('en-US')} | ${mean((x) => x.tools.length).toFixed(1)} | ${mean((x) => x.ms / 1000).toFixed(0)} | ${mean((x) => x.cost).toFixed(4)} |`);
}
