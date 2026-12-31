/** The command `pacenote`. The answer goes to stdout, everything else to stderr. */
import { spawnSync } from 'node:child_process';
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline/promises';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { FAST, hasAI, makeAI, STRONG } from './ai.js';
import { asPlaywright } from './export.js';
import { batch } from './batch.js';
import { Browser, findChrome, findLightpanda, installLightpanda } from './engine.js';
import { host, isPrivate } from './guard.js';
import { loadLogin, saveLogin, siteOf } from './login.js';
import { serve } from './mcp.js';
import { notes } from './notes.js';
import { passages } from './read.js';
import { Agent } from './agent.js';
import { tell } from './say.js';
import { connect } from './setup.js';
import { report } from './trace.js';
import { fillIn, home, Trails } from './trail.js';

const HELP = `Pacenote, a web navigator for AI

  pacenote "<task>" --start <address>    does a task on the web and prints the answer
  pacenote notes <address> [words]       shows what an AI would see of a page
  pacenote read <address> "<question>"   the part of a page that is about a question
  pacenote batch <file>                  many tasks: one per line, or lines of JSON {"task", "start"}
  pacenote mcp                           for Claude Code, Codex, Cursor and other AI programs
  pacenote setup [program ...]           connects Pacenote with these programs on this computer
           setup --print                 only shows how to do it by hand
           setup --remove                takes it out again
  pacenote routes                        what it remembers
           routes <site> <number>        one way, step by step   (--playwright prints it as a script)
           routes forget <site> [number]
  pacenote login <address>               sign in once by hand, in a Chrome window
  pacenote install                       fetches the browser Lightpanda now instead of later
  pacenote doctor                        is everything ready?

Options
  --start <address>      where to begin
  --browser <name>       lightpanda (default) or chrome
  --show                 with chrome: shows the window
  --model <name>         the AI for normal steps       (${FAST})
  --strong <name>        the AI for hard moments       (${STRONG}, or: none)
                         also openai:<model>, gemini:<model>, openrouter:<model>, ollama:<model>, custom:<model>
  --only <sites>         websites it may visit, with commas between them
  --secret <name=VAR>    a password from an environment variable. The AI only ever sees {{name}}.
                         name=VAR@shop.com ties it to one website. With mcp it has to be
  --yes                  may pay, delete, send and upload files without asking. With setup: does not ask
  --npx                  with setup: the programs start it with npx, not from where it is now
  --schema <file>        a JSON schema; the answer then is JSON
  --report <file>        writes a replay of everything as one HTML file
  --json                 prints the whole result as JSON
  --steps <n>            gives up after n rounds       (40)
  --max-cost <dollars>   stops when this is used up
  --budget <tokens>      size of the notes per page    (1000)
  --parallel <n>         for batch                     (4)
  --no-memory            does not use or keep any routes
  --no-check             skips the second look at the result
  --no-login             does not use a saved sign-in
  --quiet                prints only the answer
`;

const OPTIONS = {
  start: { type: 'string', short: 's' }, browser: { type: 'string', short: 'b' }, show: { type: 'boolean' }, model: { type: 'string', short: 'm' }, strong: { type: 'string' }, only: { type: 'string', multiple: true }, secret: { type: 'string', multiple: true },
  yes: { type: 'boolean', short: 'y' }, schema: { type: 'string' }, report: { type: 'string', short: 'r' }, json: { type: 'boolean' }, steps: { type: 'string' }, 'max-cost': { type: 'string' }, budget: { type: 'string' }, parallel: { type: 'string', short: 'p' },
  memory: { type: 'boolean', default: true }, check: { type: 'boolean', default: true }, login: { type: 'boolean', default: true }, quiet: { type: 'boolean', short: 'q' }, playwright: { type: 'boolean' }, print: { type: 'boolean' }, remove: { type: 'boolean' }, npx: { type: 'boolean' }, help: { type: 'boolean', short: 'h' }, version: { type: 'boolean', short: 'v' },
};
const WORDS = new Set(['run', 'notes', 'read', 'batch', 'mcp', 'setup', 'routes', 'login', 'install', 'doctor', 'help']);

class Usage extends Error {}
const err = process.stderr;
const color = (n, t) => (err.isTTY && !process.env.NO_COLOR ? `\x1b[${n}m${t}\x1b[0m` : t);
const dim = (t) => color(2, t);
const say = (t) => err.write(`${t}\n`);
const number = (v, name) => { if (v === undefined) return undefined; const n = Number(v); if (!Number.isFinite(n) || n <= 0) throw new Usage(`--${name} needs a number, not "${v}"`); return n; };
const readText = (f) => { try { return readFileSync(f === '-' ? 0 : f, 'utf8'); } catch (e) { throw new Usage(`cannot read ${f}: ${e.message}`); } };
const readData = (f) => { try { return JSON.parse(readText(f)); } catch (e) { throw e instanceof Usage ? e : new Usage(`${f} is not valid JSON: ${e.message}`); } };
const person = () => Boolean(process.stdin.isTTY && err.isTTY);
async function question(text) { const r = createInterface({ input: process.stdin, output: err }); try { return (await r.question(text)).trim(); } finally { r.close(); } }

/** What a task needs, from the command line. */
function options(v) {
  const secrets = {};
  for (const s of v.secret || []) {
    const m = /^(\w+)=(\w+)(?:@(.+))?$/.exec(s);
    if (!m) throw new Usage(`--secret wants name=VARIABLE, not "${s}". The value itself belongs in the environment, where nobody sees it.`);
    if (!process.env[m[2]]) throw new Usage(`The environment variable ${m[2]} is empty.`);
    secrets[m[1]] = m[3] ? { value: process.env[m[2]], site: m[3] } : process.env[m[2]];
    if (process.env[m[2]].length < 4) say(color(33, `The secret ${m[1]} is shorter than 4 characters. The AI sees it if a page shows it in the middle of a text.`));
  }
  const only = (v.only || []).flatMap((x) => x.split(',')).map((x) => x.trim()).filter(Boolean);
  return {
    engine: v.browser, ...(v.model ? { ai: v.model } : {}), ...(v.strong ? { strong: v.strong === 'none' ? false : v.strong } : {}), only, secrets, budget: number(v.budget, 'budget'), maxSteps: number(v.steps, 'steps'), maxCost: number(v['max-cost'], 'max-cost'),
    ...(v.memory ? {} : { trails: false }), check: v.check, ...(v.schema ? { schema: readData(v.schema) } : {}), allow: v.yes ? 'all' : person() ? 'ask' : 'none',
  };
}

/** A saved sign-in for the start page. The agent then stays on that site unless told otherwise. */
function signIn(o, v, start) {
  const state = v.login ? loadLogin(start) : undefined;
  if (!state) return {};
  return { state, ...(o.only.length ? {} : { only: [siteOf(start).split(':')[0]] }) };
}

function follow(v) {
  if (v.quiet) return () => {};
  return (e) => {
    if (e.type === 'open') say(dim(`open ${e.url}`));
    if (e.type === 'act') say(`  ${e.ok ? (e.idle ? color(33, '!') : color(32, '·')) : color(31, '✕')} ${e.text}`);
    if (e.type === 'info') say(dim(`  ${e.text}`));
  };
}

const money = (c) => (c ? `, $${c < 0.01 ? c.toFixed(4) : c.toFixed(2)}` : '');
const summary = (r) => `${(r.ms / 1000).toFixed(1)} s, ${r.spent.calls} AI call${r.spent.calls === 1 ? '' : 's'}, ${(r.spent.in + r.spent.out).toLocaleString('en-US')} tokens${money(r.spent.cost)}${r.known ? ', the way was known' : ''}`;

async function task(goal, v) {
  if (!goal) throw new Usage('Which task? For example: pacenote "What is the cheapest travel book?" --start books.toscrape.com');
  if (!v.start) throw new Usage('Where should it begin? Add --start <address>.');
  const o = options(v);
  const asks = person() ? {
    confirm: async (q) => /^y(es)?$/i.test(await question(`${color(33, '?')} ${q.what} on ${host(q.url)}. This ${q.why}. Allow it? [y/N] `)),
    answer: (q) => question(`${color(33, '?')} ${q}\n  `),
  } : {};
  const ctl = new AbortController();
  process.once('SIGINT', () => { say('Stopping…'); ctl.abort(); process.once('SIGINT', () => process.exit(130)); });
  const signed = signIn(o, v, v.start);
  if (signed.state && !v.quiet) say(dim(`Signed in on ${siteOf(v.start)} as saved.${signed.only ? ' It stays on this site; --only allows others.' : ''}`));
  const browser = await Browser.launch({ browser: o.engine, show: v.show, say });
  let r;
  try { r = await new Agent({ ...o, ...signed, ...asks, browser, start: v.start, on: follow(v), signal: ctl.signal }).run(goal); } finally { await browser.close(); }
  if (v.json) console.log(JSON.stringify({ ...r, trace: undefined, route: r.route ? r.route.goal : null }, null, 2));
  else if (r.ok) console.log(r.data !== undefined ? JSON.stringify(r.data, null, 2) : r.answer || 'Done.');
  else say(color(31, `Not done: ${r.why}`));
  if (!v.quiet) say(dim(summary(r)));
  // After the answer, so that it is not lost if the file cannot be written.
  if (v.report) { writeFileSync(v.report, report(r.trace)); if (!v.quiet) say(dim(`Replay: ${v.report}`)); }
  return r.ok ? 0 : 1;
}

async function many(file, v) {
  if (!file) throw new Usage('Which file? One task per line, or lines of JSON such as {"task": "...", "start": "..."}');
  const text = readText(file).trim();
  let jobs;
  try { jobs = text.startsWith('[') ? JSON.parse(text) : text.split('\n').filter((l) => l.trim()).map((l) => (l.trim().startsWith('{') ? JSON.parse(l) : { task: l.trim() })); } catch (e) { throw new Usage(`${file}: ${e.message}`); }
  const o = options(v);
  jobs = jobs.map((j) => ({ start: v.start, ...j }));
  const lost = jobs.findIndex((j) => !j.task || !j.start);
  if (lost >= 0) throw new Usage(`Task ${lost + 1} has no ${jobs[lost].task ? 'start address. Add "start" to it, or --start for all' : 'text'}.`);
  const full = jobs.map((j) => ({ ...j, ...signIn(o, v, j.start) }));
  let n = 0;
  const t0 = Date.now();
  const all = await batch(full, {
    ...o, allow: v.yes ? 'all' : 'none', parallel: number(v.parallel, 'parallel') || 4, trails: v.memory ? new Trails() : false,
    done: (r, job) => { n++; console.log(JSON.stringify({ task: job.task, start: job.start, ok: r.ok, answer: r.data ?? r.answer, ...(r.why ? { why: r.why } : {}), url: r.url, ms: r.ms, known: r.known, cost: Number((r.spent.cost || 0).toFixed(5)) })); if (!v.quiet) say(`${dim(`${n}/${jobs.length}`)} ${r.ok ? color(32, '✓') : color(31, '✕')} ${job.task.slice(0, 90)} ${dim(summary(r))}`); },
  });
  if (v.report) writeFileSync(v.report, report(all.map((r) => r.trace).filter(Boolean), { title: `${all.length} tasks` }));
  const good = all.filter((r) => r.ok).length;
  if (!v.quiet) say(dim(`${good} of ${all.length} done in ${((Date.now() - t0) / 1000).toFixed(1)} s${money(all.reduce((a, r) => a + (r.spent.cost || 0), 0))}`));
  return good === all.length ? 0 : 1;
}

/** Opens one page and does something with it. */
async function visit(address, v, job) {
  if (!address) throw new Usage('Which address?');
  const browser = await Browser.launch({ browser: v.browser, show: v.show, say });
  try {
    const page = await browser.newPage({ state: v.login ? loadLogin(address) : undefined });
    const where = await page.goto(address);
    const out = await job(await page.index(), where);
    if (where.wall) say(color(33, `The site asks visitors to prove they are human (${where.wall}).`));
    console.log(out);
    return 0;
  } finally { await browser.close(); }
}

const inWords = (route) => route.steps.map((s, i) => `  ${i + 1}. ${tell({ verb: s.verb, value: s.value, enter: s.enter }, s.print?.name || s.print?.text || '')}${s.choose ? '   (the AI decides this one each time)' : s.part ? '   (the AI decides this one if the task asks for something else)' : s.maybe ? '   (only if it is there)' : ''}`).join('\n');

async function routes([first, second, third], v) {
  const trails = new Trails();
  const sites = (() => { try { return readdirSync(join(home(), 'sites')).filter((f) => f.endsWith('.json')); } catch { return []; } })();
  const read = (f) => JSON.parse(readFileSync(join(home(), 'sites', f), 'utf8'));
  if (!first) {
    const all = sites.map(read).filter((s) => s.routes.length);
    if (!all.length) { console.log('Nothing yet. Every task that goes well is remembered.'); return 0; }
    for (const s of all) { console.log(s.host); s.routes.forEach((r, i) => console.log(`  ${i + 1}  ${r.goal}   ${dim(`${r.steps.length} ${r.steps.length === 1 ? 'step' : 'steps'}${r.at ? ', reads the answer by itself' : ''}, used ${r.uses} ${r.uses === 1 ? 'time' : 'times'}, learned ${r.learned}`)}`)); }
    return 0;
  }
  if (first === 'forget' && !second) throw new Usage('Forget the ways of which website? For example: pacenote routes forget shop.com');
  const at = first === 'forget' ? second : first;
  const nr = Number(first === 'forget' ? third : second);
  const f = sites.find((x) => { const h = read(x).host; return h === at || h === host(`https://${at}`); });
  if (!f) throw new Usage(`Nothing is remembered about "${at}".`);
  const site = await trails.site(read(f).host);
  if (first === 'forget') {
    const gone = nr ? [site.routes[nr - 1]].filter(Boolean) : [...site.routes];
    gone.forEach((r) => trails.forget(site, r));
    await trails.save(site);
    console.log(`Forgot ${gone.length} ${gone.length === 1 ? 'way' : 'ways'} on ${site.host}.`);
    return 0;
  }
  const list = nr ? [site.routes[nr - 1]].filter(Boolean) : site.routes;
  if (!list.length) throw new Usage(`There is no number ${nr}.`);
  for (const r of list) console.log(v.playwright ? asPlaywright(r, `${isPrivate(site.host.split(':')[0]) ? 'http' : 'https'}://${site.host}`) : `${r.goal}\n  0. opened ${fillIn(r.start, r.inputs)}\n${inWords(r)}\n${dim(`  learned ${r.learned}, used ${r.uses} ${r.uses === 1 ? 'time' : 'times'}. The first time took ${r.first.calls} AI ${r.first.calls === 1 ? 'call' : 'calls'}${money(r.first.cost)}.`)}\n`);
  return 0;
}

async function login(address) {
  if (!address) throw new Usage('Which address? For example: pacenote login github.com');
  if (!person()) throw new Usage('A person has to sign in, so this only works in a terminal.');
  const browser = await Browser.launch({ browser: 'chrome', show: true });
  try {
    const page = await browser.newPage();
    await page.goto(address);
    say(`A Chrome window is open. Sign in there. ${color(1, 'Then press Enter here.')}`);
    await question('');
    const { cookies } = saveLogin(address, await page.saveState());
    say(cookies ? `Saved for ${siteOf(address)} on this computer only. Tasks that start there now begin signed in.` : `The site ${siteOf(address)} has set no cookies, so there is nothing to save.`);
    return cookies ? 0 : 1;
  } finally { await browser.close(); }
}

async function setup(only, v) {
  const { ok } = await connect({
    name: 'pacenote', title: 'Pacenote', bin: fileURLToPath(new URL('../bin/pacenote.js', import.meta.url)), only, print: v.print, remove: v.remove, yes: v.yes, npx: v.npx,
    say: v.print ? console.log : say, ask: person() ? question : undefined, example: 'use pacenote to find the cheapest travel book on books.toscrape.com',
  }).catch((e) => { throw new Usage(e.message); }); // it only throws if there is no program of that name
  return ok ? 0 : 1;
}

async function doctor() {
  let ok = true;
  const line = (good, text) => { if (!good) ok = false; console.log(`${good ? '✓' : '✕'} ${text}`); };
  const [lp, chrome] = [findLightpanda(), findChrome()];
  const run = lp && spawnSync(lp, ['version'], { encoding: 'utf8', timeout: 10000 });
  const why = run && run.status !== 0 && (run.error?.message || run.stderr.trim().split('\n').pop() || `it ended with ${run.status ?? run.signal}`);
  line(Number(process.versions.node.split('.')[0]) >= 22, `Node ${process.versions.node}`);
  if (why) line(Boolean(chrome), `Lightpanda at ${lp} does not start: ${why.slice(0, 300)}${chrome ? '\n  So Chrome does the work' : ''}`);
  else line(lp, lp ? `Lightpanda ${run.stdout.trim()} at ${lp}` : 'Lightpanda is not here yet. It comes with the first task, or now with: pacenote install');
  console.log(`  Chrome ${chrome ? `at ${chrome}` : 'is not installed; only needed for `login` and `--browser chrome`'}`);
  if (!hasAI()) line(false, 'No AI yet. Sign in with `ant auth login`, or set ANTHROPIC_API_KEY, or install Claude Code, or use --model ollama:<name>');
  else { const t = Date.now(); try { const a = await makeAI(FAST).ask({ system: 'Answer with one word.', text: 'Say: ready' }); line(true, `${FAST} answers (${a.text.trim().slice(0, 20)}, ${Date.now() - t} ms)`); } catch (e) { line(false, `${FAST}: ${e.message}`); } }
  console.log(`  Memory: ${home()}`);
  return ok ? 0 : 1;
}

/** @param {string[]} argv @returns {Promise<number>} the exit code */
export async function main(argv) {
  let v;
  let rest;
  try { ({ values: v, positionals: rest } = parseArgs({ args: argv, options: OPTIONS, allowPositionals: true, allowNegative: true })); } catch (e) { say(`${e.message.split('. To specify')[0]}\nSee: pacenote --help`); return 2; }
  if (v.version) { console.log(JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8')).version); return 0; }
  const word = WORDS.has(rest[0]) ? rest.shift() : rest.length ? 'run' : 'help';
  if (v.help || word === 'help') { console.log(HELP); return 0; }
  try {
    switch (word) {
      case 'run': return await task(rest.join(' '), v);
      case 'batch': return await many(rest[0], v);
      case 'notes': return await visit(rest[0], v, (snap, where) => { const n = notes(snap, { goal: rest.slice(1).join(' '), budget: number(v.budget, 'budget') }); return v.json ? JSON.stringify({ url: where.url, title: where.title, text: n.text, whole: n.whole, tokens: n.tokens, controls: n.controls, left: n.left }, null, 2) : `PAGE: ${where.title} (${where.url})${n.whole ? '' : ' (shortened)'}\n${n.text}${n.left ? `\nNot shown: ${n.left}` : ''}\n${dim(`${n.seen} of ${n.controls} controls, about ${n.tokens} tokens`)}`; });
      case 'read': if (!rest[1]) throw new Usage('What do you want to know? pacenote read <address> "<question>"'); return await visit(rest[0], v, (snap) => passages(snap, rest.slice(1).join(' '), number(v.budget, 'budget') || 800));
      case 'mcp': { const { check, maxSteps, maxCost, allow, schema, engine, ...o } = options(v); await serve({ ...o, engine, say, yes: v.yes, report: v.report, state: v.login ? loadLogin : undefined }); return 0; }
      case 'setup': return await setup(rest, v);
      case 'routes': return await routes(rest, v);
      case 'login': return await login(rest[0]);
      case 'install': console.log(await installLightpanda(say)); return 0;
      case 'doctor': return await doctor();
      default: return 2;
    }
  } catch (e) {
    say(color(31, e.message));
    return e instanceof Usage ? 2 : 1;
  }
}
