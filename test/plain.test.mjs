/**
 * The plain reader shows a page the way most AI agents get it today: as the snapshot of Playwright.
 * Unsnag's visitors read with it, and their numbers are only fair if nothing is missing and nothing is added.
 * So Playwright reads the same pages here, in Chrome, and every line has to be the same.
 */
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { after, before, test } from 'node:test';
import { chromium } from 'playwright-core';
import { Browser, findChrome } from '../src/index.js';

const DOT = 'data:image/gif;base64,R0lGODlhAQABAAAAACw=';
const PAGES = {
  // Plain boxes, some of them to be pressed, and what is left out because it says nothing.
  boxes: `<style>.p{cursor:pointer}.ib{display:inline-block}.i{width:16px;height:16px;display:inline-block}</style><h1>Bag</h1>
    <div class="send p"><span class="ib"><div class="i"></div><div>Reply</div></span> <span class="ib"><div class="i"></div><div>Forward</div></span></div>
    <div><span>Garlic bread</span><span><span class="minus">-</span> <span class="plus">+</span></span></div><div><span>Cake</span><span class="ib">-</span><span class="ib">+</span></div><div><span class="ib p">S</span><span class="ib p">M</span></div>
    <div class="p i" title="Delete"></div><div class="p i" aria-label="Star"></div><a class="p" title="Close">x</a>
    <div class="p"><img src="${DOT}" alt="A mug" width="10" height="10"><h3>Blue mug</h3><p>$8.00</p><button>Add</button></div><div class="p">Only <b>one</b> line</div><div class="p"><div><div>Deep</div></div></div>
    <ul><li>one</li><li class="p">two</li><li><span class="p">three</span> · 3</li><li class="p"><span class="ib">four</span><span class="ib">4</span></li></ul><p>Read the <a href="/faq">questions</a> first.</p><p>★★★☆☆</p><p>a | b</p><span>|</span>
    <label class="p"><input type="checkbox"> Gift wrap</label><div tabindex="0">Tabbable</div><div onclick="1">Handler only</div><div class="p" style="display:flex"><span>Left</span><span>Right</span></div><img class="p" src="${DOT}" width="10" height="10">`,
  // Fields, lists, tables, states, and things that cannot be seen.
  forms: `<style>.chip{cursor:pointer;display:inline-block}.ghost{opacity:0}.none{display:none}.sr{position:absolute;width:1px;height:1px;overflow:hidden;clip:rect(0 0 0 0)}</style>
    <header><a href="/"><svg width="20" height="20"><path d="M0 0h9v9"/></svg></a><nav aria-label="Main"><ul><li><a href="/a">Sofas</a></li><li><a href="/b">Lamps</a></li></ul></nav><button aria-label="Search"><i class="fa"></i></button></header>
    <main><h1>Shop <small>new</small></h1><div><h3>Blue mug</h3><span>$8.00</span><div class="chip"></div><button>Add</button><button class="none">Remove</button><button class="ghost">Compare</button></div>
    <form><label>Email <input type="email" placeholder="you@example.com" value="a@b.c"></label><input placeholder="Voucher"><label for="q">Count</label><input id="q" type="number" value="2"><label><input type="checkbox" checked> Gift</label>
    <input type="checkbox" id="h" class="none"><label for="h" class="chip">Newsletter</label><select aria-label="Color"><option>Red</option><option selected>Blue</option></select><textarea aria-label="Note">hello</textarea><input type="date" value="2027-01-02"><input required><button disabled>Send</button></form>
    <table><thead><tr><th>Name</th><th>Price</th></tr></thead><tbody><tr><td>Tea</td><td>$4</td></tr><tr><td class="chip">Cake</td><td>—</td></tr></tbody></table>
    <div role="tablist"><div role="tab" aria-selected="true">One</div><div role="tab" aria-selected="false">Two</div></div><button aria-expanded="true" aria-pressed="true">Menu</button><button aria-selected="true">No tab</button><p aria-expanded="true" class="chip">No menu</p>
    <div aria-hidden="true">decoration</div><button aria-hidden="true">Ghost</button><span class="sr">Only for readers</span><details><summary>More</summary><p>Hidden text</p></details><div role="dialog" aria-label="Cookies"><p>We use cookies.</p><button>OK</button></div><div contenteditable>Write here</div></main>`,
  // Drawings: what is only there for other parts of them has no size.
  drawings: `<style>.p{cursor:pointer}.g::before{content:"\\25B6\\FE0E Go"}.f::before{content:"\\f015"}</style><svg role="img" aria-label="A" width="30" height="30"><title>B</title><defs><path id="p" d="M0 0h9v9"/><linearGradient><stop offset="0"/></linearGradient></defs><symbol id="y"><path d="M0 0h9"/></symbol><g><path d="M0 0h9v9"/></g><use href="#y"/><text x="3" y="9">T</text></svg>
    <svg width="60" height="60"><circle cx="10" cy="10" r="5" onclick="1"/><circle class="p" cx="30" cy="10" r="5"/><path class="p" d="M0,0"/><g class="p"><rect x="40" y="40" width="9" height="9"/><text x="40" y="55">Go</text></g></svg><svg class="p" width="20" height="20"><path d="M0 0h9v9"/></svg>
    <button><svg width="30" height="30"><title>Close it</title><path d="M0 0h9v9"/></svg></button><input type="image" alt="Pay" src="${DOT}"><hr><button class="g">x</button><button class="f"></button><a href="#c"><sup><i><b>^</b></i></sup></a>
    <div style="height:0;overflow:visible"><button>In nothing</button></div><div style="position:relative"><div><i style="position:absolute">Loose</i></div><b>Fixed</b></div>`,
  // Web components, frames, and a field that has the focus as soon as the page is there.
  parts: `<x-box></x-box><iframe srcdoc="<p>In a frame</p><button>Framed</button>"></iframe><input autofocus placeholder="Name"><div id="late"></div>
    <script>customElements.define('x-box', class extends HTMLElement { connectedCallback() { this.attachShadow({ mode: 'open' }).innerHTML = '<p>In a part</p><button>Part</button><slot></slot>'; } }); document.getElementById('late').innerHTML = '<a href="https://example.com/a?b=c">Late</a>';</script>`,
};

const chrome = findChrome();
let server;
let theirs;
let ours;
before(async () => {
  if (!chrome) return;
  server = createServer((q, r) => { r.setHeader('content-type', 'text/html; charset=utf-8'); r.end(`<!doctype html><html lang="en"><title>${q.url}</title><body>${PAGES[q.url.slice(1)] || ''}`); });
  await new Promise((ok) => { server.listen(0, '127.0.0.1', ok); });
  [theirs, ours] = await Promise.all([chromium.launch({ executablePath: chrome }), Browser.launch({ browser: process.env.TEST_BROWSER })]);
});
after(async () => { await theirs?.close(); await ours?.close(); server?.closeAllConnections(); server?.close(); });

/** The numbers differ, everything else must not. */
const lines = (text) => text.replace(/\[ref=\w+\]/g, '[ref]').split('\n');
for (const name of Object.keys(PAGES)) {
  test(`a plain reader gets what Playwright shows, line by line: ${name}`, { skip: !chrome && 'there is no Chrome on this computer' }, async () => {
    const url = `http://127.0.0.1:${server.address().port}/${name}`;
    const [a, b] = await Promise.all([theirs.newPage({ viewport: { width: 1280, height: 800 } }), ours.newPage({ plain: true })]);
    try {
      await Promise.all([a.goto(url).then(() => a.waitForTimeout(200)), b.goto(url)]);
      const snap = await b.index();
      assert.deepEqual(lines(snap.lines.join('\n')), lines(await a.locator('body').ariaSnapshot({ mode: 'ai' })));
      // Whoever reads a number can use it.
      const known = new Set(snap.nodes.map((n) => n.i));
      assert.deepEqual([...snap.lines.join('\n').matchAll(/\[ref=(\d+)\]/g)].map((m) => Number(m[1])).filter((i) => !known.has(i)), []);
    } finally { await Promise.all([a.close(), b.close()]); }
  });
}
