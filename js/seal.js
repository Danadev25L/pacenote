/**
 * Runs in every frame and every worker of a page that is opened with `sealed`, before any script of the website.
 *
 * The gate in the browser stops what must not leave. This script closes the ways around the gate, and keeps
 * everything the page writes inside this page. Without it the other tabs of a person notice: an app whose requests
 * fail may believe that its session is broken, and delete the sign-in that all its tabs share.
 *
 * `inner`: this is a worker of a frame of another website.
 */
function seal(inner) {
  'use strict';
  const G = globalThis;
  /** Not every browser has all of this, and one part must never keep the next one from its work. */
  const part = (work) => { try { work(); } catch { /* there is nothing to close here */ } };
  const put = (o, name, value) => { try { Object.defineProperty(o, name, { value, writable: false, configurable: false }); } catch { /* it is closed already */ } };
  /** Pages look whether something is there, so it is better gone than broken. */
  const none = (o, ...names) => { for (const n of names) part(() => { if (o && n in o && !(delete o[n] && !(n in o))) put(o, n, undefined); }); };
  const no = (name = 'NotAllowedError') => new DOMException('only looking', name);
  const refuse = (o, ...names) => { for (const n of names) if (o && n in o) put(o, n, () => Promise.reject(no())); };

  // A frame of another website has a gate of its own. When the frame is taken away, the browser lets go of everything
  // that waits there, so such a frame may read, but it sends nothing. (Nobody can read what is in it anyway.)
  const far = inner || (() => { try { return Boolean(G.window) && !G.top.document; } catch { return true; } })();
  const reads = (method) => /^(GET|HEAD)$/i.test(method);

  // 1. Ways out that the gate does not see

  // A socket that never opens, as if the network were down: apps go on without it.
  if (G.WebSocket) part(() => {
    const State = { CONNECTING: 0, OPEN: 1, CLOSING: 2, CLOSED: 3 };
    const Socket = class WebSocket extends EventTarget {
      constructor(url) {
        super();
        Object.assign(this, { url: String(url), readyState: 0, bufferedAmount: 0, protocol: '', extensions: '', binaryType: 'blob' });
        setTimeout(() => { if (this.readyState < 3) { this.readyState = 3; this.#tell('error', Event); this.#tell('close', G.CloseEvent || Event); } }, 0);
      }
      #tell(name, Kind) { const e = new Kind(name); part(() => this['on' + name]?.(e)); this.dispatchEvent(e); }
      send() {}
      close() { this.readyState = 3; }
    };
    Object.assign(Socket, State); Object.assign(Socket.prototype, State);
    put(G, 'WebSocket', Socket);
  });
  none(G, 'RTCPeerConnection', 'webkitRTCPeerConnection', 'WebTransport', 'WebSocketStream', 'SharedWorker', 'PushManager', 'fetchLater', 'PaymentRequest', 'IdentityCredential');
  none(G.Navigator?.prototype, 'serviceWorker');
  if (G.BroadcastChannel) put(BroadcastChannel.prototype, 'postMessage', () => {});
  // Goodbyes are sent when a page closes, and then the gate may be gone already.
  if (G.Navigator && 'sendBeacon' in Navigator.prototype) put(Navigator.prototype, 'sendBeacon', () => true);
  if (G.fetch) part(() => {
    const real = G.fetch;
    put(G, 'fetch', function fetch(what, how) {
      const late = how?.keepalive ?? what?.keepalive;
      return (late || far) && !reads(how?.method ?? what?.method ?? 'GET') ? Promise.reject(new TypeError('Failed to fetch')) : real.call(this ?? G, what, how);
    });
  });
  if (far && G.XMLHttpRequest) part(() => {
    const X = XMLHttpRequest.prototype, { open, send } = X, bad = new WeakSet();
    put(X, 'open', function (method, ...more) { bad[reads(method) ? 'delete' : 'add'](this); return open.call(this, method, ...more); });
    put(X, 'send', function (body) {
      if (!bad.has(this)) return send.call(this, body);
      setTimeout(() => { for (const name of ['error', 'loadend']) this.dispatchEvent(new ProgressEvent(name)); }, 0);
    });
  });

  // 2. What the page writes stays in this page, what it reads is the real thing

  const layered = (real) => {
    const own = new Map(), P = Storage.prototype;
    const read = P.getItem, name = P.key, many = Object.getOwnPropertyDescriptor(P, 'length').get;
    const keys = () => {
      const list = [];
      for (let i = 0; i < many.call(real); i++) { const k = name.call(real, i); if (!own.has(k)) list.push(k); }
      for (const [k, v] of own) if (v !== null) list.push(k);
      return list;
    };
    const api = {
      getItem: (k) => (own.has(String(k)) ? own.get(String(k)) : read.call(real, k)),
      setItem: (k, v) => { own.set(String(k), String(v)); },
      removeItem: (k) => { own.set(String(k), null); },
      clear: () => { for (const k of keys()) own.set(k, null); },
      key: (i) => keys()[i] ?? null,
    };
    return new Proxy(Object.create(P), {
      get: (_, k) => (typeof k === 'symbol' ? undefined : k === 'length' ? keys().length : Object.hasOwn(api, k) ? api[k] : api.getItem(k) ?? undefined),
      set: (_, k, v) => { api.setItem(k, v); return true; },
      deleteProperty: (_, k) => { api.removeItem(k); return true; },
      has: (_, k) => typeof k === 'string' && (k in api || k === 'length' || api.getItem(k) !== null),
      ownKeys: () => keys(),
      getOwnPropertyDescriptor: (_, k) => { const v = typeof k === 'string' ? api.getItem(k) : null; return v === null ? undefined : { value: v, writable: true, enumerable: true, configurable: true }; },
    });
  };
  if (G.Storage) part(() => { const l = layered(G.localStorage); Object.defineProperty(G, 'localStorage', { get: () => l, configurable: false }); });

  if (G.Document) part(() => {
    const own = new Map(); // cookies that the page has set, null for one it has taken away
    const over = (text) => {
      const all = new Map(text.split('; ').filter(Boolean).map((c) => [c.split('=')[0], c]));
      for (const [k, v] of own) if (v === null) all.delete(k); else all.set(k, v);
      return [...all.values()].join('; ');
    };
    const real = Object.getOwnPropertyDescriptor(Document.prototype, 'cookie');
    Object.defineProperty(Document.prototype, 'cookie', {
      configurable: false, enumerable: true,
      get() { return over(real.get.call(this)); },
      set(text) {
        const [pair, ...rest] = String(text).split(';');
        const end = (n) => rest.map((x) => x.trim().split(/=(.*)/s)).find(([k]) => k.toLowerCase() === n)?.[1];
        const age = end('max-age'), at = end('expires');
        own.set(pair.split('=')[0].trim(), (age !== undefined ? Number(age) <= 0 : at !== undefined && Date.parse(at) < Date.now()) ? null : pair.trim());
      },
    });
  });
  if (G.CookieStore) { put(CookieStore.prototype, 'set', async () => {}); put(CookieStore.prototype, 'delete', async () => {}); }

  // A write into a database answers like one, and does nothing. New databases may be set up, they are empty.
  if (G.IDBObjectStore) part(() => {
    for (const name of ['put', 'add', 'delete', 'clear']) {
      const real = IDBObjectStore.prototype[name];
      put(IDBObjectStore.prototype, name, function (...a) { return this.transaction.mode === 'readwrite' ? this.count() : real.apply(this, a); });
    }
    for (const name of ['update', 'delete']) put(IDBCursor.prototype, name, function () { const s = this.source; return (s.objectStore ?? s).count(); });
    // A higher version would rebuild the database, and the other tabs would have to let go of it. So it opens as it is.
    const open = IDBFactory.prototype.open;
    put(IDBFactory.prototype, 'open', function (name) { return open.call(this, name); });
    put(IDBFactory.prototype, 'deleteDatabase', function () { return this.open('nothing to delete'); });
  });
  if (G.Cache) part(() => {
    for (const name of ['put', 'add', 'addAll']) put(Cache.prototype, name, async () => {});
    put(Cache.prototype, 'delete', async () => false); put(CacheStorage.prototype, 'delete', async () => false);
  });
  refuse(G.StorageBucketManager?.prototype, 'delete');
  // The files that a website keeps in the browser
  refuse(G.FileSystemFileHandle?.prototype, 'createWritable', 'createSyncAccessHandle', 'move', 'remove');
  refuse(G.FileSystemDirectoryHandle?.prototype, 'removeEntry', 'move', 'remove');
  refuse(G.FileSystemHandle?.prototype, 'move', 'remove');
  // Locks are shared by all tabs of a website, and one can be taken away from another. This page has locks of its own.
  if (G.LockManager) part(() => {
    const real = LockManager.prototype.request, mine = `only looking ${Math.random()} `;
    put(LockManager.prototype, 'request', function (name, ...more) { return real.call(this, mine + name, ...more); });
  });

  // 3. Nothing on the screen, in the ears or on the disk of the person

  if (!G.window) return;
  // The reader puts its own `open` here, which stays in this window. Frames without the reader open nothing.
  part(() => { G.open = () => null; });
  put(G, 'print', () => {}); put(G, 'alert', () => {}); put(G, 'confirm', () => false); put(G, 'prompt', () => null);
  refuse(G, 'showOpenFilePicker', 'showSaveFilePicker', 'showDirectoryPicker');
  refuse(G.navigator, 'share', 'requestMIDIAccess');
  refuse(G.MediaDevices?.prototype, 'getUserMedia', 'getDisplayMedia');
  refuse(G.CredentialsContainer?.prototype, 'get', 'create', 'store');
  refuse(G.Clipboard?.prototype, 'read', 'readText', 'write', 'writeText');
  refuse(G.Element?.prototype, 'requestFullscreen');
  part(() => { const real = Document.prototype.execCommand; put(Document.prototype, 'execCommand', function (name, ...a) { return /^(copy|cut|paste)$/i.test(name) ? false : real.call(this, name, ...a); }); });
  if (G.Notification) put(Notification, 'requestPermission', async (f) => { f?.('denied'); return 'denied'; });
  if (G.Geolocation) for (const name of ['getCurrentPosition', 'watchPosition']) put(Geolocation.prototype, name, (_, bad) => { setTimeout(() => bad?.({ code: 1, message: 'only looking', PERMISSION_DENIED: 1 }), 0); return 0; });
  if (G.HTMLMediaElement) part(() => { put(HTMLMediaElement.prototype, 'play', () => Promise.reject(no())); });
  none(G, 'AudioContext', 'webkitAudioContext', 'speechSynthesis');
  // The number on the icon of an app, and the dialogs that let a website at a device
  refuse(G.Navigator?.prototype, 'setAppBadge', 'clearAppBadge');
  for (const kind of ['USB', 'HID', 'Bluetooth', 'Serial']) refuse(G[kind]?.prototype, 'requestDevice', 'requestPort');
  // With the header of the gate this would be an error, and old pages would end there. It has no effect in a browser of today.
  part(() => { const { get } = Object.getOwnPropertyDescriptor(Document.prototype, 'domain'); Object.defineProperty(Document.prototype, 'domain', { get, set() {}, configurable: false }); });

  // Files made by the page itself never pass the gate, and a new window would be a page that nobody watches.
  const D = G.document;
  const known = (name) => { const seek = (w) => { try { if (w.name === name) return true; } catch { /* of another website */ } for (let i = 0; i < w.length; i++) if (seek(w[i])) return true; return false; }; return seek(G.top); };
  const stay = (el, name) => { const to = el?.getAttribute?.(name); if (to && !/^_(self|parent|top)$/i.test(to) && !known(to)) el.removeAttribute(name); };
  /** Keeps a click or a form in this window. True for a click that must not do anything. */
  const tame = (el, e) => {
    const link = el?.closest?.('a,area'), by = el?.closest?.('button,input,label') ?? el, form = el?.localName === 'form' ? el : by?.form;
    for (const x of [link, form, D.querySelector('base[target]')]) stay(x, 'target');
    stay(by, 'formtarget');
    link?.removeAttribute('ping');
    if (!link) return false;
    const to = String(link.href?.baseVal ?? link.href ?? '');
    return link.hasAttribute('download') || (/^[a-z][\w+.-]*:/i.test(to) && !/^(https?|javascript|about):/i.test(to)) || Boolean(e && (e.ctrlKey || e.metaKey || e.shiftKey || e.button === 1));
  };
  const sends = (form, by) => far && /^post$/i.test(by?.getAttribute?.('formmethod') ?? form?.getAttribute?.('method') ?? '');
  part(() => { const click = HTMLElement.prototype.click; put(HTMLElement.prototype, 'click', function () { if (!tame(this)) click.call(this); }); });
  for (const name of ['submit', 'requestSubmit']) part(() => {
    const real = HTMLFormElement.prototype[name];
    if (real) put(HTMLFormElement.prototype, name, function (...a) { tame(this); if (a[0]) tame(a[0]); if (!sends(this, a[0])) real.apply(this, a); });
  });
  // A click that a script makes on something in a link: only here it is certain what it is made on.
  part(() => {
    const send = EventTarget.prototype.dispatchEvent;
    put(EventTarget.prototype, 'dispatchEvent', function (e) { return /^(aux)?click$/.test(e?.type) && tame(this, e) ? true : send.call(this ?? G, e); });
  });
  // The link may be around the web component in which something is pressed, so all of the way counts.
  const pressed = (e) => { if (e.composedPath().filter((x) => x.localName).some((x) => tame(x, e))) e.preventDefault(); };
  // Enter and the space bar press what has the focus. If that lies in a closed shadow root, only the element around it can be
  // seen from here. By itself such an element does nothing with these keys, so the browser does nothing, and the page may go on.
  const ROOMY = /-|^(article|aside|blockquote|body|div|footer|h[1-6]|header|main|nav|p|section|span)$/;
  const keyed = (e) => {
    const el = e.composedPath()[0];
    if (!/^(Enter| )$/.test(e.key) || !ROOMY.test(el?.localName) || el.isContentEditable) return;
    e.preventDefault();
    let said = false;
    Object.defineProperties(e, { defaultPrevented: { get: () => said }, preventDefault: { value: () => { said = true; } } });
  };
  const sent = (e) => { tame(e.target); tame(e.submitter); if (sends(e.target, e.submitter)) e.preventDefault(); };
  const played = (e) => { e.target.pause?.(); };
  // The page does not hear that it is closed. What it sends at that moment would leave when nobody stands at the gate any more.
  const deaf = (e) => { if (e.type !== 'visibilitychange' || D.visibilityState === 'hidden') e.stopImmediatePropagation(); };
  const ears = { click: pressed, auxclick: pressed, keydown: keyed, submit: sent, play: played, pagehide: deaf, beforeunload: deaf, unload: deaf, visibilitychange: deaf, freeze: deaf };
  const add = G.EventTarget.prototype.addEventListener;
  const listen = () => { for (const name in ears) add.call(G, name, ears[name], true); };
  part(listen);
  // From outside nobody sees what is pressed in a closed shadow root, so there is an ear inside too.
  const inside = (root) => { if (root) for (const name of ['click', 'auxclick', 'keydown', 'submit']) add.call(root, name, ears[name], true); return root; };
  part(() => {
    const real = Element.prototype.attachShadow;
    put(Element.prototype, 'attachShadow', function (how) { return inside(real.call(this, how)); });
  });
  // One that stands in the HTML of the page is not made by a script, but this is how a script gets at it.
  for (const [Kind, name] of [[G.ElementInternals, 'shadowRoot'], [G.Element, 'shadowRoot']]) part(() => {
    const { get } = Object.getOwnPropertyDescriptor(Kind.prototype, name);
    Object.defineProperty(Kind.prototype, name, { get() { return inside(get.call(this)); }, configurable: true, enumerable: true });
  });
  // Another program of this computer, such as the one for mail, must not start.
  const elsewhere = (url) => /^[a-z][\w+.-]*:/i.test(url) && !/^(https?|about|blob|data|javascript):/i.test(url);
  part(() => add.call(G.navigation, 'navigate', (e) => { if (elsewhere(e.destination.url)) e.preventDefault(); }));
  // A page that writes itself anew takes all listeners away.
  for (const name of ['open', 'write', 'writeln']) part(() => {
    const real = Document.prototype[name];
    put(Document.prototype, name, function (...a) { const r = real.apply(this, a); listen(); return r; });
  });

  // Rules for loading pages ahead go past the gate, so they are gone before the browser reads them.
  part(() => new MutationObserver((all) => {
    for (const { addedNodes } of all) for (const n of addedNodes) if (n.localName === 'script' && /^speculationrules$/i.test(n.type)) n.remove();
  }).observe(D, { childList: true, subtree: true }));
}
