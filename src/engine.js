/**
 * The browser. Finds or starts Lightpanda (or Chrome, if asked) and drives it
 * over the Chrome DevTools Protocol. No Puppeteer, no Playwright.
 */
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createWriteStream, existsSync } from 'node:fs';
import { chmod, mkdir, mkdtemp, rename, rm } from 'node:fs/promises';
import { createServer } from 'node:net';
import { homedir, tmpdir } from 'node:os';
import { delimiter, join } from 'node:path';
import { Readable } from 'node:stream';
import { setTimeout as nap } from 'node:timers/promises';
import { gaps } from './gaps.js';
import { whole } from './guard.js';
import { pageScript } from './inpage.js';
import { plainScript } from './plain.js';
import { tame } from './text.js';

const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));

// ------------------------------------------------------------ finding a browser

export const LIGHTPANDA_VERSION = '1.0.11';

/**
 * Official release files and their SHA-256, so a changed download is refused. For Linux it is always the build that brings
 * everything along. The other one is no faster and only starts on systems with glibc 2.38 or newer, so not on Debian 12, Ubuntu 22.04 or Alpine.
 */
const RELEASE = {
  'darwin-arm64': ['lightpanda-aarch64-macos', '0abcfce928daa82d7ff7235351abc5b3f4fe906f5ce7a87d3765cced1e01ca53'],
  'darwin-x64': ['lightpanda-x86_64-macos', '3e7f8263e25054db26b8c666ea1c6628aa077190686737d2474baaa47c33d340'],
  'linux-x64': ['lightpanda-x86_64-linux-musl', '4ca13ed80b1c0d5b144405874e17561bc3fac99ed2d8d64458ebc2d591f2e42e'],
  'linux-arm64': ['lightpanda-aarch64-linux-musl', '268c9038ea8cdc0764a1fd55bbaa036bc22fed42722f7a948cfcaa3af4c9130b'],
};

const cacheDir = () => join(process.env.XDG_CACHE_HOME || join(homedir(), '.cache'), 'pacenote');
const onPath = (name) => (process.env.PATH || '').split(delimiter).map((d) => join(d, name)).find((p) => existsSync(p));
const cached = () => join(cacheDir(), `lightpanda-${LIGHTPANDA_VERSION}`);

export function findLightpanda() {
  const places = [process.env.PACENOTE_BROWSER, process.env.LIGHTPANDA_EXECUTABLE_PATH, onPath('lightpanda'), cached(),
    join(homedir(), '.cache', 'lightpanda-node', 'lightpanda')];
  return places.find((p) => p && existsSync(p)) || null;
}

export function findChrome() {
  const mac = '/Applications/';
  const places = [process.env.CHROME_PATH, `${mac}Google Chrome.app/Contents/MacOS/Google Chrome`, `${mac}Chromium.app/Contents/MacOS/Chromium`,
    `${mac}Brave Browser.app/Contents/MacOS/Brave Browser`, onPath('google-chrome'), onPath('google-chrome-stable'), onPath('chromium'), onPath('chromium-browser'),
    'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe'];
  return places.find((p) => p && existsSync(p)) || null;
}

/** Downloads the official Lightpanda build for this computer and checks it. */
export async function installLightpanda(say = () => {}) {
  if (existsSync(cached())) return cached();
  const key = `${process.platform}-${process.arch}`;
  const file = RELEASE[key];
  if (!file) throw new Error(`Lightpanda has no build for ${key}. On Windows use WSL, or run with --browser chrome.`);
  const [name, sha] = file;
  await mkdir(cacheDir(), { recursive: true });
  say(`Downloading Lightpanda ${LIGHTPANDA_VERSION} (about 90 MB, once)…`);
  const res = await fetch(`https://github.com/lightpanda-io/browser/releases/download/${LIGHTPANDA_VERSION}/${name}`);
  if (!res.ok) throw new Error(`Download failed: HTTP ${res.status}`);
  const part = `${cached()}.${process.pid}.part`;
  const hash = createHash('sha256');
  const out = createWriteStream(part);
  for await (const chunk of Readable.fromWeb(res.body)) { hash.update(chunk); if (!out.write(chunk)) await new Promise((ok) => out.once('drain', ok)); }
  await new Promise((ok, no) => out.end((e) => (e ? no(e) : ok())));
  if (hash.digest('hex') !== sha) { await rm(part, { force: true }); throw new Error('The Lightpanda download does not match its official checksum, so it was thrown away.'); }
  await chmod(part, 0o755);
  await rename(part, cached());
  return cached();
}

const freePort = () => new Promise((ok, no) => { const s = createServer(); s.once('error', no); s.listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => ok(port)); }); });

// ------------------------------------------------------------------- the wire

const gone = () => new Error('the browser closed the connection');

/** One DevTools connection. */
class Wire {
  #ws; #id = 0; #wait = new Map(); #subs = new Set(); closed = false;

  /** `tries`: Chrome turns some away when many knock at the same moment, so knock again. */
  static async open(url, tries = 1) {
    const w = new Wire();
    for (let i = 1; ; i++) {
      w.#ws = new WebSocket(url);
      try { await new Promise((ok, no) => { w.#ws.onopen = ok; w.#ws.onerror = (e) => no(new Error(`cannot reach the browser: ${e.message || url}`)); }); break; } catch (e) { if (i >= tries) throw e; await sleep(20 * 2 ** i); }
    }
    w.#ws.onmessage = (m) => {
      const d = JSON.parse(m.data);
      if (d.id) { const p = w.#wait.get(d.id); w.#wait.delete(d.id); if (d.error) p?.no(new Error(d.error.message)); else p?.ok(d.result); } else for (const f of w.#subs) f(d);
    };
    w.#ws.onclose = () => w.#end();
    return w;
  }

  /** Everybody who still waits for an answer hears that none will come. */
  drop(e) { const all = [...this.#wait.values()]; this.#wait.clear(); for (const p of all) p.no(e); }
  #end() { this.closed = true; this.drop(gone()); }

  send(method, params = {}, sessionId = undefined, timeout = 30000) {
    if (this.closed) return Promise.reject(gone());
    return new Promise((ok, no) => {
      const id = ++this.#id;
      const t = setTimeout(() => { this.#wait.delete(id); no(new Error(`${method} took longer than ${timeout / 1000} s`)); }, timeout);
      this.#wait.set(id, { ok: (v) => { clearTimeout(t); ok(v); }, no: (e) => { clearTimeout(t); no(e); } });
      this.#ws.send(JSON.stringify({ id, method, params, sessionId }));
    });
  }

  on(f) { this.#subs.add(f); return () => this.#subs.delete(f); }
  close() { this.#end(); try { this.#ws.close(); } catch { /* already gone */ } }
}

// --------------------------------------------------------------- the browser

export class Browser {
  /** @type {{page: Page, ok: () => void, no: (e: Error) => void}[]} pages that wait for a free place */
  #line = [];

  /** @param {{kind?: 'lightpanda'|'chrome', url: string, stop?: () => Promise<void>, child?: import('node:child_process').ChildProcess, places?: number}} o `places`: how many pages may be open at once */
  constructor(o) { this.kind = o.kind || 'lightpanda'; this.url = o.url; this.child = o.child; this.pid = o.child?.pid; this.places = o.places || Infinity; this.pages = new Set(); this.stop = o.stop || (async () => {}); }

  /** Has the browser that we started ended? */
  get gone() { const { child } = this; return Boolean(child) && (child.exitCode !== null || child.signalCode !== null); }

  /**
   * Starts a browser of its own on a free local port. If nobody asked for Lightpanda by name and it does not run on this computer, Chrome does the work, if there is one.
   * @param {{browser?: 'lightpanda'|'chrome', path?: string, install?: boolean, args?: string[], say?: (m: string) => void, show?: boolean, pages?: number}} [o]
   *   `pages`: how many may be open at once, 64 if not set. More than that wait until one is closed. (Lightpanda alone would stop at 16. Chrome has no limit unless you set one.)
   */
  static async launch(o = {}) {
    const kind = o.browser || process.env.PACENOTE_ENGINE;
    if (kind === 'chrome') return launchChrome(o);
    if (kind && kind !== 'lightpanda') throw new Error(`Unknown browser "${kind}". Use lightpanda or chrome.`);
    try { return await Browser.#lightpanda(o); } catch (e) {
      if (kind || o.path || o.install === false || !findChrome()) throw e;
      o.say?.(`${e.message.trim().replace(/[^.!?]$/, '$&.')} Chrome is used instead.`);
      return launchChrome(o);
    }
  }

  static async #lightpanda(o) {
    let path = o.path || findLightpanda();
    if (!path) { if (o.install === false) throw new Error('Lightpanda is not installed. Run: pacenote install'); path = await installLightpanda(o.say); }
    const port = await freePort();
    const places = o.pages || 64;
    const child = spawn(path, ['serve', '--host', '127.0.0.1', '--port', String(port), '--log-level', 'fatal', '--disable-metrics',
      '--cdp-max-connections', String(places), '--load-resources', 'stylesheet', '--load-resources', 'iframe', ...(o.args || [])], { stdio: ['ignore', 'ignore', 'pipe'], env: { ...process.env, LIGHTPANDA_DISABLE_TELEMETRY: 'true' } });
    const { stop, log } = keeper(child);
    const url = `ws://127.0.0.1:${port}/`;
    for (let i = 0; ; i++) {
      try { (await Wire.open(url)).close(); break; } catch (e) { if (i > 100 || child.exitCode !== null) { await stop(); throw new Error(`Lightpanda did not start. ${log().slice(-400) || e.message}`); } await sleep(30); }
    }
    return new Browser({ url, stop, child, places });
  }

  /** Uses a browser that is already running, such as a Lightpanda cloud address. */
  static connect(url, kind = 'lightpanda') { return new Browser({ kind, url }); }

  /** Every page gets its own connection and its own cookies. If all places are taken, it waits until a page is closed. */
  async newPage(o = {}) {
    const page = new Page(this);
    if (this.pages.size < this.places) this.pages.add(page);
    else {
      const hint = setTimeout(() => process.emitWarning(`All ${this.places} pages are in use, so newPage() waits until one is closed. Browser.launch({ pages }) allows more.`), 10000);
      try { await new Promise((ok, no) => { this.#line.push({ page, ok, no }); }); } finally { clearTimeout(hint); }
    }
    try { await page.open(o); } catch (e) { await page.close(); throw e; }
    return page;
  }

  /** A page was closed. The next one in line gets its place. */
  left(page) {
    if (!this.pages.delete(page) || !this.#line.length) return;
    const next = this.#line.shift();
    this.pages.add(next.page);
    next.ok();
  }

  async close() {
    for (const { no } of this.#line.splice(0)) no(gone());
    await Promise.all([...this.pages].map((p) => p.close()));
    await this.stop();
  }
}

/**
 * Waits on a pipe that only we hold open. When it closes, we are gone, however that happened (a crash, a `kill -9`), and the browser has to go too.
 * Programs that use an MCP server often end it the hard way, so this is no rare case.
 */
const WATCH = 'read -r _; kill -9 "$BROWSER"; if [ -n "$FOLDER" ]; then pkill -9 -f "$FOLDER"; sleep 1; rm -rf "$FOLDER"; fi';
function watch(child, dir) {
  if (process.platform === 'win32' || !child.pid) return;
  const w = spawn('/bin/sh', ['-c', WATCH, 'pacenote-watch'], { stdio: ['pipe', 'ignore', 'ignore'], detached: true, env: { PATH: process.env.PATH, BROWSER: String(child.pid), FOLDER: dir } });
  w.on('error', () => {}).unref();
  w.stdin.on('error', () => {}).unref();
  child.once('exit', () => w.kill('SIGKILL')); // from now on its number may belong to somebody else
}

/** Makes sure a started browser never outlives us. `dir`: the folder made for it, which goes with it. */
function keeper(child, dir = '', cleanup = async () => {}) {
  let text = '';
  watch(child, dir);
  child.stderr?.on('data', (d) => { text = (text + d).slice(-4000); });
  const kill = () => { if (child.exitCode === null) child.kill('SIGKILL'); };
  process.once('exit', kill);
  const stop = async () => {
    process.off('exit', kill);
    if (child.exitCode === null && child.signalCode === null) {
      // First politely. If that does not help within a moment, not politely.
      const gone = new Promise((ok) => { child.once('exit', ok); });
      const hard = setTimeout(kill, 1500);
      child.kill('SIGTERM');
      await gone;
      clearTimeout(hard);
    }
    child.stderr?.destroy(); // a stuck helper of the browser can hold on to it, and we would wait for that one
    await cleanup();
  };
  return { stop, log: () => text };
}

async function launchChrome(o) {
  const path = o.path || findChrome();
  if (!path) throw new Error('Chrome was not found. Set CHROME_PATH, or use Lightpanda.');
  const dir = await mkdtemp(join(tmpdir(), 'pacenote-chrome-'));
  // Without the three about the background, Chrome puts a page to sleep as soon as the window of another page lies over it. Then every move of the mouse takes 5 seconds.
  const child = spawn(path, [...(o.show ? [] : ['--headless=new']), '--remote-debugging-port=0', `--user-data-dir=${dir}`, '--no-first-run', '--no-default-browser-check', '--disable-background-networking',
    '--disable-backgrounding-occluded-windows', '--disable-renderer-backgrounding', '--disable-background-timer-throttling',
    '--disable-sync', '--mute-audio', '--window-size=1280,800', ...(o.args || []), 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
  const { stop, log } = keeper(child, dir, async () => {
    // Now and then a helper of Chrome gets stuck while it starts and stays behind. The folder is ours alone, so its name finds only ours.
    if (process.platform !== 'win32') await new Promise((ok) => spawn('pkill', ['-KILL', '-f', dir], { stdio: 'ignore' }).once('error', ok).once('exit', ok));
    await rm(dir, { recursive: true, force: true, maxRetries: 5 }).catch(() => {});
  });
  for (let i = 0; i < 300; i++) {
    const m = /DevTools listening on (ws:\S+)/.exec(log());
    if (m) return new Browser({ kind: 'chrome', url: m[1], stop, child, places: o.pages });
    if (child.exitCode !== null) break;
    await sleep(50);
  }
  await stop();
  throw new Error(`Chrome did not start. ${log().slice(-300)}`);
}

// ------------------------------------------------------------------- one page

const KEYS = { Enter: ['Enter', 13, '\r'], Tab: ['Tab', 9], Escape: ['Escape', 27], Backspace: ['Backspace', 8], Delete: ['Delete', 46], ArrowUp: ['ArrowUp', 38], ArrowDown: ['ArrowDown', 40],
  ArrowLeft: ['ArrowLeft', 37], ArrowRight: ['ArrowRight', 39], Home: ['Home', 36], End: ['End', 35], PageUp: ['PageUp', 33], PageDown: ['PageDown', 34], Space: ['Space', 32, ' '] };
const MOD = { Alt: 1, Control: 2, Ctrl: 2, Meta: 4, Cmd: 4, Shift: 8 };

/** What a browser can show as text. Of anything else there is nothing to read. */
const SHOWN = /html|xml|json|javascript|^text\/plain/i;

export class Page {
  #wire; #s; #ctx; #stop = new AbortController(); #busy = new Set(); #loads = 0; #doc = 0; #next = [1, 1e6]; #quiet = 0; #main = ''; #type = ''; #over = false;

  constructor(browser) { this.browser = browser; this.plain = false; this.status = null; this.errors = []; this.requests = []; this.visited = []; }

  /** Is it closed, or did the browser let go of it? */
  get closed() { return this.#over || !this.#wire || this.#wire.closed; }

  /** @param {{state?: object, before?: string[], after?: string[], plain?: boolean}} [o] `plain`: read only what the page itself says, without any guesses */
  async open(o = {}) {
    this.plain = Boolean(o.plain);
    this.#wire = await Wire.open(this.browser.url, 6);
    const w = this.#wire;
    this.#ctx = (await w.send('Target.createBrowserContext')).browserContextId;
    const { targetId } = await w.send('Target.createTarget', { url: 'about:blank', browserContextId: this.#ctx });
    this.#s = (await w.send('Target.attachToTarget', { targetId, flatten: true })).sessionId;
    w.on((e) => this.#event(e));
    await Promise.all([this.send('Page.enable'), this.send('Runtime.enable'), this.send('Network.enable')]);
    if (this.browser.kind === 'lightpanda') await this.send('LP.configureLoading', { externalStylesheets: true }).catch(() => {});
    await this.send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
    // The same page on every computer, no matter whether its owner likes dark windows.
    if (this.browser.kind !== 'lightpanda') await this.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'light' }] });
    for (const source of [...(this.browser.kind === 'lightpanda' ? [`(${gaps})()`] : []), ...(o.before || []), `(${pageScript})()`, ...(o.after || [])]) await this.send('Page.addScriptToEvaluateOnNewDocument', { source });
    if (o.state) await this.loadState(o.state);
  }

  #event(e) {
    if (e.sessionId && e.sessionId !== this.#s) return;
    const p = e.params;
    switch (e.method) {
      case 'Page.loadEventFired': this.#loads++; break;
      case 'Page.frameNavigated': if (!p.frame.parentId) { this.#doc++; this.#busy.clear(); if (p.frame.url && p.frame.url !== 'about:blank') this.visited.push(p.frame.url); } break;
      case 'Network.requestWillBeSent':
        if (/^(XHR|Fetch|Document|Script|Stylesheet)$/i.test(p.type || '')) { this.#busy.add(p.requestId); this.#quiet = Date.now(); }
        if (/^(XHR|Fetch)$/i.test(p.type || '')) { this.requests.push({ id: p.requestId, method: p.request.method, url: p.request.url }); if (this.requests.length > 200) this.requests.shift(); }
        break;
      case 'Network.responseReceived': { const r = this.requests.find((x) => x.id === p.requestId); if (r) { r.status = p.response.status; r.type = p.response.mimeType; }
        // The first document belongs to the page itself, the others to frames in it.
        if (/^Document$/i.test(p.type || '') && (this.#main ||= p.frameId) === p.frameId) { this.status = p.response.status; this.#type = p.response.mimeType || Object.entries(p.response.headers || {}).find(([k]) => /^content-type$/i.test(k))?.[1].split(';')[0].trim() || ''; }
        break;
      }
      case 'Network.loadingFailed': { const r = this.requests.find((x) => x.id === p.requestId); if (r) r.failed = true; }
      // falls through
      case 'Network.loadingFinished': this.#busy.delete(p.requestId); this.#quiet = Date.now(); break;
      case 'Runtime.exceptionThrown': this.errors.push(String(p.exceptionDetails?.exception?.description || p.exceptionDetails?.text || 'error').split('\n')[0].slice(0, 200)); if (this.errors.length > 50) this.errors.shift(); break;
      case 'Page.javascriptDialogOpening': this.#wire.send('Page.handleJavaScriptDialog', { accept: true }, this.#s).catch(() => {}); break;
      default:
    }
  }

  send(method, params, timeout) { const { aborted, reason } = this.#stop.signal; return aborted ? Promise.reject(reason) : this.#wire.send(method, params, this.#s, timeout); }

  /** Ends everything that waits for this page, and nothing new can begin. `halt()` without a reason lets it go on. */
  halt(why = '') {
    if (why) { const e = new Error(why); this.#stop.abort(e); this.#wire.drop(e); } else if (this.#stop.signal.aborted) this.#stop = new AbortController();
  }

  /** Does nothing for a while. */
  rest(ms) { const { signal } = this.#stop; return nap(ms, undefined, { signal }).catch(() => { throw signal.reason; }); }

  /** Runs a function inside the page and brings back plain data. */
  async eval(fn, ...args) {
    const expression = typeof fn === 'string' ? fn : `(${fn})(${args.map((a) => JSON.stringify(a) ?? 'undefined').join(',')})`;
    const r = await this.send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
    return r.result?.value;
  }

  /** Calls one of our own helpers inside the page. */
  async call(name, ...args) {
    // JSON text both ways: faster than letting the browser describe a big object.
    const r = await this.eval(`JSON.stringify(window.__pacenote?.${name}(${args.map((a) => JSON.stringify(a) ?? 'undefined').join(',')}) ?? null)`);
    return r ? JSON.parse(r) : null;
  }

  async goto(url, { timeout = 20000 } = {}) {
    const to = whole(url);
    const was = this.status;
    this.status = null;
    this.#type = '';
    const { errorText, loaderId, isDownload } = await this.send('Page.navigate', { url: to }, timeout + 5000);
    if (errorText) throw new Error(isDownload ? `${to} is a file to download, not a web page` : `could not open ${to}: ${errorText}`);
    // If only the part behind the # is new, the page stays and nothing is loaded.
    if (!loaderId) this.status ??= was;
    await this.settle({ timeout, load: Boolean(loaderId) });
    return this.where();
  }

  /** Where are we, and did the site turn us away? */
  async where() {
    const [url, title] = await this.eval('[location.href, document.title]').catch(() => ['', '']);
    let wall = '';
    if (this.browser.kind === 'lightpanda') { const s = await this.send('LP.getPageStatus').catch(() => null); if (s) { this.status = s.httpStatus || this.status; wall = s.botChallenge || ''; } }
    return { url, title: tame(title), status: this.status, wall };
  }

  async history(step) {
    const h = await this.send('Page.getNavigationHistory').catch(() => null);
    const to = h?.entries?.[h.currentIndex + step];
    if (to) await this.send('Page.navigateToHistoryEntry', { entryId: to.id }); else await this.eval(`history.go(${step})`);
    await this.settle({ load: true });
  }

  /**
   * Waits until the page is calm: loaded, no requests running, nothing changing.
   * Gives up after `timeout`, because some pages never stop moving.
   */
  async settle({ timeout = 6000, idle = 120, load = false } = {}) {
    const end = Date.now() + timeout;
    const doc = this.#doc;
    if (load) while (this.#doc === doc && Date.now() < end && this.status === null && !this.#wire.closed) await this.rest(15); else await this.rest(30);
    while (Date.now() < end) {
      const c = await this.call('calm').catch(() => null);
      if (this.#wire.closed) throw gone();
      const quietFor = Date.now() - this.#quiet;
      const still = c && !c.due && c.idle >= idle && (c.ready === 'complete' || (c.ready === 'interactive' && quietFor > 1500));
      if (still && (this.#busy.size === 0 ? quietFor >= 60 : quietFor > 2500)) return true;
      await this.rest(c ? Math.max(20, Math.min(120, c.due || idle - c.idle)) : 60);
    }
    return false;
  }

  /**
   * The page as a tree of numbered controls, headings and texts. Read plainly it is what an ordinary AI agent sees:
   * `lines` is the page as text, in the form of Playwright's snapshots.
   */
  async index(plain = this.plain) {
    let snap = null;
    for (let i = 0; i < 4 && !snap; i++) {
      try { await this.eval(`window.__pacenote || (${pageScript})()${plain ? `; window.__pacenote.plain || (${plainScript})()` : ''}`); await this.call('startAt', ...this.#next); snap = await (plain ? this.call('plain', this.browser.kind === 'lightpanda') : this.call('index')); } catch (e) { if (i === 3) throw e; await this.settle({ timeout: 2000 }); }
    }
    const last = await this.call('last');
    if (last) this.#next = this.#next.map((n, i) => Math.max(n, last[i]));
    // An empty page says nothing, and an AI would try it again and again.
    if (!plain && !snap.nodes.length && this.#type && !SHOWN.test(this.#type)) snap.nodes.push({ k: 'text', t: `This is a file (${this.#type}), not a web page. What is in it cannot be read here.`, p: -1 });
    return snap;
  }

  // -------------------------------------------------------------------- hands

  mouse(type, x, y, extra = {}) { return this.send('Input.dispatchMouseEvent', { type, x, y, button: type === 'mouseMoved' && !extra.buttons ? 'none' : 'left', clickCount: type === 'mouseMoved' ? 0 : 1, ...extra }); }

  async clickAt(x, y, { double = false, button = 'left' } = {}) {
    await this.mouse('mouseMoved', x, y);
    for (let n = 1; n <= (double ? 2 : 1); n++) { await this.mouse('mousePressed', x, y, { clickCount: n, button }); await this.mouse('mouseReleased', x, y, { clickCount: n, button }); }
  }

  async dragTo(from, to) {
    await this.mouse('mouseMoved', from.x, from.y);
    await this.mouse('mousePressed', from.x, from.y);
    for (let i = 1; i <= 8; i++) await this.mouse('mouseMoved', from.x + ((to.x - from.x) * i) / 8, from.y + ((to.y - from.y) * i) / 8, { buttons: 1, button: 'left' });
    await this.mouse('mouseReleased', to.x, to.y);
  }

  wheel(x, y, dy) { return this.send('Input.dispatchMouseEvent', { type: 'mouseWheel', x, y, deltaX: 0, deltaY: dy }); }
  insert(text) { return this.send('Input.insertText', { text }); }

  /** Presses a key or a chord such as "Control+A". */
  async press(chord) {
    const parts = chord.split('+').filter(Boolean);
    const last = parts.pop() || '+';
    let modifiers = 0;
    for (const p of parts) modifiers |= MOD[p[0].toUpperCase() + p.slice(1).toLowerCase()] || 0;
    const name = Object.keys(KEYS).find((k) => k.toLowerCase() === last.toLowerCase() || k.toLowerCase() === `arrow${last.toLowerCase()}`) || { esc: 'Escape', return: 'Enter', ' ': 'Space', del: 'Delete' }[last.toLowerCase()];
    const [code, vk, text] = name ? KEYS[name] : [/^[a-z]$/i.test(last) ? `Key${last.toUpperCase()}` : last, last.toUpperCase().charCodeAt(0), modifiers & ~8 ? undefined : last];
    const e = { key: name === 'Space' ? ' ' : name || last, code, windowsVirtualKeyCode: vk, modifiers };
    await this.send('Input.dispatchKeyEvent', { type: 'keyDown', ...e, ...(text ? { text } : {}) });
    await this.send('Input.dispatchKeyEvent', { type: 'keyUp', ...e });
  }

  /** Types letter by letter, for fields that listen to every key. */
  async typeSlow(text) { for (const ch of text) { await this.send('Input.dispatchKeyEvent', { type: 'keyDown', key: ch, text: ch }); await this.send('Input.dispatchKeyEvent', { type: 'keyUp', key: ch }); } }

  async setFiles(n, files) {
    const { result } = await this.send('Runtime.evaluate', { expression: `(() => { const e = window.__pacenote.elementOf(${Number(n)}); return e?.localName === 'label' && e.control ? e.control : e; })()` });
    await this.send('DOM.setFileInputFiles', { files, objectId: result.objectId });
  }

  async screenshot() { return Buffer.from((await this.send('Page.captureScreenshot', { format: 'png' })).data, 'base64'); }

  // -------------------------------------------------------- staying signed in

  /** Cookies and local storage, so a sign-in can be used again. */
  async saveState() {
    const cookies = (await this.send('Network.getAllCookies').catch(() => this.#wire.send('Storage.getCookies', { browserContextId: this.#ctx }))).cookies;
    const [origin, storage] = await this.eval('[location.origin, (() => { try { return { ...localStorage } } catch { return {} } })()]');
    return { cookies, storage: Object.keys(storage || {}).length ? { [origin]: storage } : {} };
  }

  async loadState(state) {
    if (state.cookies?.length) await this.send('Network.setCookies', { cookies: state.cookies });
    if (Object.keys(state.storage || {}).length) await this.send('Page.addScriptToEvaluateOnNewDocument', { source: `(() => { const s = ${JSON.stringify(state.storage)}[location.origin]; try { if (s && !sessionStorage.__pn) { sessionStorage.__pn = 1; for (const k in s) localStorage.setItem(k, s[k]); } } catch {} })()` });
  }

  async close() {
    this.#over = true;
    if (this.#wire && !this.#wire.closed) {
      await this.#wire.send('Target.disposeBrowserContext', { browserContextId: this.#ctx }, undefined, 2000).catch(() => {});
      this.#wire.close();
    }
    this.browser.left(this);
  }
}
