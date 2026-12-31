/** Starts a Chrome of its own with an empty profile and throws both away at the end. It makes what only a browser can: a PNG, flow charts, a PDF. */
import { spawn } from 'node:child_process';
import { existsSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const PLACES = [
  process.env.CHROME_PATH,
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  '/Applications/Chromium.app/Contents/MacOS/Chromium',
  '/usr/bin/google-chrome', '/usr/bin/google-chrome-stable', '/usr/bin/chromium', '/usr/bin/chromium-browser',
  'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe',
];

/** One empty page. `send` speaks the DevTools protocol, `show` puts in HTML, `run` runs a function or a script in the page. */
export async function chrome() {
  const program = PLACES.find((p) => p && existsSync(p));
  if (!program) throw new Error('There is no Chrome here. Set CHROME_PATH to its place.');
  const home = mkdtempSync(join(tmpdir(), 'pacenote-docs-'));
  // The commands go through a pipe, so no port is open while it runs.
  const child = spawn(program, ['--headless=new', '--remote-debugging-pipe', `--user-data-dir=${home}`, '--no-first-run', '--no-default-browser-check', '--hide-scrollbars', '--mute-audio', 'about:blank'], { stdio: ['ignore', 'ignore', 'ignore', 'pipe', 'pipe'] });
  const [, , , to, from] = child.stdio;
  const waiting = new Map();
  let last = 0;
  const gone = (why) => { for (const { no } of waiting.values()) no(new Error(why)); waiting.clear(); };
  child.on('error', (e) => gone(e.message)).on('exit', () => gone('Chrome has ended'));
  to.on('error', () => {});
  let rest = [];
  from.on('data', (data) => {
    // The answers stand one after the other, each ends with a zero. A PDF comes in many pieces.
    for (let end; (end = data.indexOf(0)) >= 0; data = data.subarray(end + 1)) {
      const { id, result, error } = JSON.parse(Buffer.concat([...rest, data.subarray(0, end)]).toString());
      rest = [];
      const w = waiting.get(id);
      waiting.delete(id);
      if (w) error ? w.no(new Error(error.message)) : w.ok(result);
    }
    if (data.length) rest.push(data);
  });
  const command = (method, params = {}, sessionId, ms = 60000) => new Promise((ok, no) => {
    const id = ++last;
    const late = setTimeout(() => { waiting.delete(id); no(new Error(`Chrome did not answer ${method} in ${ms / 1000} s`)); }, ms);
    waiting.set(id, { ok: (x) => { clearTimeout(late); ok(x); }, no: (e) => { clearTimeout(late); no(e); } });
    to.write(`${JSON.stringify({ id, method, params, sessionId })}\0`);
  });
  const close = async () => {
    const ended = child.exitCode !== null ? null : new Promise((ok) => child.once('exit', ok));
    await command('Browser.close', {}, undefined, 5000).catch(() => child.kill());
    await ended;
    rmSync(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  };

  try {
    const { targetId } = await command('Target.createTarget', { url: 'about:blank' });
    const { sessionId } = await command('Target.attachToTarget', { targetId, flatten: true });
    const send = (method, params) => command(method, params, sessionId);
    const { frameTree } = await send('Page.getFrameTree');
    const show = (html) => send('Page.setDocumentContent', { frameId: frameTree.frame.id, html });
    const run = async (what, ...args) => {
      const expression = typeof what === 'string' ? what : `(${what})(${args.map((a) => JSON.stringify(a)).join(',')})`;
      const { result, exceptionDetails: bad } = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
      if (bad) throw new Error(bad.exception?.description ?? bad.text);
      return result.value;
    };
    return { send, show, run, close };
  } catch (e) { await close(); throw e; }
}
