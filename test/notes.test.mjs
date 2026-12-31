import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { after, before, test } from 'node:test';
import { notes } from '../src/notes.js';
import { Browser } from '../src/index.js';

const goods = [['Green tea', 4], ['Blue cup', 9], ['Tea pot', 25], ['Black tea', 6]];
const PAGES = {
  '/cards': `<h1>All products</h1><p>Free delivery today.</p><ul>${goods.map(([n, p]) => `<li><a href="/x"><img src="x.png" alt="${n} photo"></a><h3><a href="/${p}">${n}</a></h3><span>$${p}.00</span><form action="/add"><button>Add to cart</button></form></li>`).join('')}</ul>`,
  '/many': `<h1>All products</h1><p>Free delivery today.</p><ul>${Array.from({ length: 80 }, (_, i) => `<li><h3>Mug number ${i}</h3><p>A mug for coffee, tea and other warm drinks, made by hand.</p><span>$${i}.00</span><button>Add mug ${i} to cart</button></li>`).join('')}</ul>`,
  '/twice': `<h1>Shop</h1><div>${goods.map(([n, p]) => `<div class="item"><button aria-label="Details of ${n}"><img src="x.png"></button><button aria-label="Details of ${n}">${n}</button><p>A very long text about what it is, how it was made, who made it and why one would want to have it at home, that nobody ever reads.</p><b>$${p}.00</b><button>Add to cart</button></div>`).join('')}</div>${'<p>Paragraph about gardens, bridges and old trains, so that the page gets long.</p>'.repeat(200)}`,
  '/bar': `<style>.bar,.cookie,.chat{position:fixed;z-index:1000}.chat{position:absolute}</style><div class="bar"><nav><a href="/a">Shoes</a> <a href="/b">Hats</a></nav></div><div class="chat"><div><button>Chat</button></div></div>
    <div class="cookie"><p>We use cookies.</p><button>Accept</button></div><h1>Hats</h1><p>Warm hats.</p>`,
};
let server;
let browser;
const snaps = {};
before(async () => {
  server = createServer((q, r) => { r.setHeader('content-type', 'text/html'); r.end(`<!doctype html><title>${q.url}</title>${PAGES[q.url] || ''}`); });
  await new Promise((ok) => { server.listen(0, '127.0.0.1', ok); });
  browser = await Browser.launch({ browser: process.env.TEST_BROWSER });
  await Promise.all(Object.keys(PAGES).map(async (path) => { const p = await browser.newPage(); await p.goto(`http://127.0.0.1:${server.address().port}${path}`); snaps[path] = await p.index(); }));
});
after(async () => { await browser.close(); server.close(); });

test('a small page is shown whole, in reading order', () => {
  const { text, whole } = notes(snaps['/cards']);
  assert.equal(whole, true);
  assert.match(text, /^# All products\nFree delivery today\.\n- \[\d+\] Green tea photo\n# Green tea\n- \[\d+\] Green tea · \$4\.00\nform: \[\d+\] button Add to cart\n- /);
});

test('a row named in the task is shown, however far down it is', () => {
  const v = notes(snaps['/many'], { goal: 'Put mug number 41 in the cart', budget: 500 });
  assert.equal(v.whole, false);
  assert.ok(v.tokens < 620, `${v.tokens} tokens`);
  assert.match(v.text, /# Mug number 41\n- \$41\.00 · \[\d+\] button Add mug 41 to cart/);
  assert.match(v.text, /… \+\d+ rows/);
});

test('a row whose title is a button keeps its title', () => {
  const v = notes(snaps['/twice'], { goal: 'Put the blue cup in the cart', budget: 300 });
  assert.match(v.text, /Details of Blue cup.*\$9\.00.*button Add to cart/);
});

test('a bar with the menu and a lone button are no popups, a cookie box is one', () => {
  const { text } = notes(snaps['/bar']);
  assert.equal(text.split('POPUP').length, 2, text);
  assert.match(text, /POPUP: We use cookies\. · \[\d+\] button Accept/);
  assert.match(text, /\[\d+\] button Chat/);
});
