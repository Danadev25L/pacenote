import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { after, before, test } from 'node:test';
import { compare, MOST, number } from '../src/compare.js';
import { Browser, outline } from '../src/index.js';
import { passages } from '../src/read.js';
import { parse } from '../src/say.js';
import { seek } from '../src/seek.js';
import { spot } from '../src/trail.js';

const FILES = { '/bill.pdf': 'application/pdf', '/all.zip': 'application/zip' };
const filler = Array.from({ length: 160 }, (_, i) => `<p>Paragraph ${i} talks about gardens, bridges and old trains at some length, so that the page gets long.</p>`).join('');
const PAGES = {
  '/towers': `<h1>Towers</h1><table>
    <tr><th>Name</th><th>City</th><th>Floors</th><th>Opened</th></tr>
    <tr><td rowspan=2>Twin</td><td>Rome</td><td>10</td><td>May 3, 1999</td></tr>
    <tr><td>Oslo</td><td>20</td><td>June 1, 2001</td></tr>
    <tr><td colspan=2>Wide Hall</td><td><a href="#x">1,030</a></td><td></td></tr>
    <tr><td>Cone</td><td>Bern</td><td rowspan=2>40</td><td>March 9, 1971</td></tr>
    <tr><td>Dome</td><td>Lima</td><td>July 7, 2004</td></tr>
    <tr><td>Edge</td><td>Kyiv</td><td>50</td><td>August 8, 2005</td></tr>
    <tr><td>Total</td><td></td><td>9,999</td><td></td></tr></table>${filler}`,
  '/shop': `<h1>Mugs</h1>${filler}${Array.from({ length: 12 }, (_, r) => `<div class="row">${[0, 1, 2].map((c) => { const n = r * 3 + c; return `<div class="card"><img src="x.png" alt="photo"><h3>Mug ${String.fromCharCode(65 + (n % 26))}${n}</h3><p>£${(20 + ((n * 7) % 36)).toFixed(2)}</p><p>In stock</p><button>Add to cart</button></div>`; }).join('')}</div>`).join('')}`,
  '/news': `<table>${Array.from({ length: 12 }, (_, i) => `<tr><td>${i + 1}.</td><td><a href="/${i}">Story number ${['one', 'two', 'three', 'four', 'five', 'six', 'seven', 'eight', 'nine', 'ten', 'eleven', 'twelve'][i]}</a></td></tr><tr><td colspan=2>${(i * 37) % 100} points by sam ${i} hours ago | <a href="/c${i}">${(i * 53) % 90} comments</a></td></tr>`).join('')}</table>${filler}`,
  '/small': '<h1>Desk</h1><p>The refund desk is open on Tuesdays.</p>',
  // Functions that a small browser may not have. Without them this page would stop before it writes anything.
  '/fonts': '<h1>Fonts</h1><script>let n = 0; document.fonts.forEach(() => n++); for (const f of document.fonts) n++; document.getAnimations(); scrollTo(0, 0); document.body.append(`Ready ${[...document.fonts.values()].length}`);</script>',
  // Text that only the style sheet writes. People see it, so it counts.
  '/drawn': `<style>.x u:before{content:'\\00D7'}.new::before{content:"New: "}.n::after{content:" (" attr(data-n) ")"}.icon::before{content:"\\f015"}.off::before{content:"no";display:none}
    @media print{.p::before{content:"print"}}.alt::before{content:"\\2605" / "Star"}.step::before{content:counter(n) ". "}.v{--w:"Var "}.v::before{content:var(--w)}.crumb li{display:inline}
    .crumb li + li::before{content:"/"}.crumb li.last::before{content:none}#id.mark::before{content:"Strong "}.mark::before{content:"Weak "}.kid > ::before{content:"* "}</style>
    <button class="x"><u></u> List</button><button class="new">Coat</button><button class="n" data-n="3">Bag</button><button class="icon"></button><button class="off">Off</button><button class="p">Paper</button><button class="alt"></button>
    <button class="step">Step</button><button class="v">Name</button><button class="mark" id="id">One</button><button class="mark">Two</button><button class="kid"><b>Must</b></button>
    <ul class="crumb"><li>Home</li><li>Shop</li><li class="last">Wool</li></ul>`,
  '/ticks': `<style>.yes::before{content:"✓"}.no::before{content:"✗"}</style><table><tr><th>Plan</th><th>Logs</th><th>Login</th><th>Backup</th><th>Seats</th></tr>
    <tr><td>Basic</td><td>✗</td><td class="yes"></td><td><svg class="icon-times"></svg></td><td>—</td></tr><tr><td>Pro</td><td>✓</td><td class="no"></td><td><img src="/check-green.png"></td><td>?</td></tr></table>
    <p><span>★★★★☆</span></p><p>|</p>`,
  '/imports': '<link rel="stylesheet" href="/outer.css"><style>@import url("/third.css");</style><p class="a">First</p><p class="b">Second</p><p class="c">Third</p><p class="d">Fourth</p>',
  '/outer.css': '@import "inner.css";\n@import url(paper.css) print;\n.a { display: none }', '/inner.css': '.b { display: none }', '/paper.css': '.d { display: none }', '/third.css': '.c { display: none }',
  '/folded': '<div hidden="until-found"><p>Folded one</p></div><div style="content-visibility:hidden"><p>Folded two</p></div><div style="content-visibility:auto"><p>Open</p></div>',
  '/seams': `<style>.b{display:inline-block}</style><a href="/1"><span class="b">Pope Leo</span><span>Talks go on</span></a><p>See the <span class="b">list of parts</span>, then order.</p>
    <p><span class="b">H</span><span class="b">e</span><span class="b">y</span></p>`,
  // Things to press that have no name at all. One listener on the page hears every click, so only the hand under the mouse tells.
  '/mute': `<style>.p{cursor:pointer}.sw{width:44px;height:24px;border-radius:12px;background:#bbb}.dot{width:26px;height:26px;border-radius:50%}.ib{width:32px;height:32px}</style>
    <p>Dark mode</p><div class="p sw" data-do="dark"></div><p>News</p><div class="p sw on" data-do="toggle"></div><div class="p dot" style="background:#c22" data-do="filter" data-color="red"></div>
    <div class="p ib is-active" data-do="save" data-id="7"><svg width="16" height="16"><path d="M0 0h9"/></svg></div><div class="p ib"><svg width="16" height="16"><path d="M0 0h9"/></svg></div><div class="p ib" onclick="removeRow(3)"><svg></svg></div>
    <svg class="p" width="20" height="20" data-do="rate" data-n="4"><path d="M0 0h9"/></svg><button class="ib" data-do="addToBag"><svg></svg></button><div class="p ib"></div><div class="p" style="width:900px;height:700px;background:#eee"></div>
    <div class="p" style="width:3px;height:3px;background:red"></div><span class="p is-active">M</span><span class="p day--disabled">Sunday</span><button class="btn active">List</button><button class="active" aria-pressed="false">Grid</button><a class="active" href="/mute">Here</a>`,
  // Cards that can be pressed, with something else to press in them.
  '/menus': `<style>.pick,.cart{position:relative;display:block;width:200px;height:30px;cursor:pointer}.pick .list{position:absolute;top:34px;left:0;width:200px;background:#fff}.shut .list{display:none}.cart b{position:absolute;top:-9px;right:-9px;width:18px;height:18px}td{cursor:pointer}</style>
    <div class="pick shut" data-do="open"><span>Colour</span><div class="list"><div>Red</div><div>Blue</div></div></div>
    <div class="pick" data-do="open"><span>Size</span><div class="list"><div>Small</div><div>Large</div></div></div><br><br><br><br>
    <button class="pick" type="button">Sort by<span class="list"><i data-do="new" style="display:block">Newest</i><i data-do="old" style="display:block">Oldest</i></span></button><br><br><br><br>
    <a class="cart" href="/cart">Cart <b>3</b></a>
    <table><tr><td class="day off">4</td><td class="day taken">5</td><td class="day sel">6</td><td class="day">7</td><td class="tab off">Reviews</td></tr></table>`,
  '/cards': `<style>.card{cursor:pointer;width:300px;height:160px}.ib{width:32px;height:32px}</style><div class="card" data-do="open">Blue mug <em data-part="tag">new</em><div class="ib" data-do="save"><svg width="16" height="16"></svg></div></div>
    <a href="/green" class="card" style="display:block"><b>Green mug</b><span class="ib" id="fav" style="display:inline-block"><svg width="16" height="16"></svg></span></a><script>document.getElementById('fav').addEventListener('click', (e) => e.preventDefault());</script>`,
  // Menus and tables that somebody built by hand: the <li> or the row itself gets pressed.
  '/picks': `<style>.hand > li,.row{cursor:pointer}.shut{display:none}.drop{position:relative;width:150px;height:30px;cursor:pointer}.drop ul{position:absolute;left:0;top:34px;width:150px;height:90px}</style>
    <h2>Sort</h2><ul class="hand"><li>Newest first</li><li class="active">Lowest price</li><li title="Best rated"><i class="fa fa-star"></i></li><li>Shoes<ul class="shut"><li><a href="/boots">Boots</a></li></ul></li><li><div>Paris</div><div>France</div></li></ul>
    <h2>Listener</h2><ul id="own"><li>Red</li><li>Blue</li></ul><ul onclick="pick(event)"><li>Small</li><li>Large</li></ul><div class="drop" onclick="unfold()">Size<ul class="shut"><li>Small one</li><li>Large one</li></ul></div><div class="drop" onclick="unfold()">Colour<ul><li>Green</li><li>Grey</li></ul></div><br><br><br><br><br><br>
    <h2>Others</h2><ul class="hand"><li><a href="/home">Home</a></li><li class="nav-gap"></li><li>Milk <button>Remove</button></li><li><label><input type="checkbox">Salt</label></li><li><span onclick="pick()">Oil</span></li><li>This one tells a longer story about the weather in the north and in the south.</li></ul>
    <ul onclick="count(event)"><li><a href="/">Start</a></li><li>You are here</li></ul><ul><li>Rain</li><li tabindex="0">Sun</li></ul>
    <h2>Orders</h2><table><tr><th>Name</th><th>City</th><th>Sum</th></tr><tr class="row"><td>Anna Berg</td><td>Rome</td><td>$20</td></tr><tr class="row"><td>Tom Hall</td><td>Oslo</td><td>$35</td></tr><tr class="row"><td><a href="/3">Ida Lind</a></td><td>Bern</td><td>$12</td></tr></table>
    <script>document.querySelectorAll('#own li').forEach((li) => li.addEventListener('click', () => {}))</script>`,
  '/plain': `<style>.hand{cursor:pointer}.row .bin,.row .tip{display:none}.row:hover .bin,.row:hover .tip{display:inline}.sr{position:absolute;opacity:0}.gone{display:none}</style><h1>Bag</h1>
    <button class="icon-trash"><svg></svg></button><div class="hand swatch"></div><div class="hand">Blue</div><button><i class="material-icons">home</i></button>
    <div class="row">Green tea <button class="bin">Remove</button></div><div class="row">Hem tape <i class="tip hand">Rename</i><i class="tip hand icon-trash"></i><i class="tip">Sold by the metre</i></div><div aria-hidden="true"><button>Ghost</button></div>
    <p><label><input type="checkbox" class="sr" checked>Gift</label> <label class="hand"><input type="checkbox" class="gone">Express</label></p><svg class="hand icon-trash" width="9" height="9"><path d="M0 0h9v9"/></svg><details><summary>More</summary><p>Not yet to be read</p></details>
    <div><div class="c"><b>One</b></div><div class="c"><b>Two</b></div><div class="c"><b>Three</b></div></div>`,
  // The same button in many places: on another level, very deep down, with an id that is there twice, in a web component, in a frame.
  '/alike': `<div><button>Card</button></div><button>Page</button>${'<div>'.repeat(9)}<button>Deep</button>${'</div>'.repeat(9)}<section>${'<div>'.repeat(9)}<button>Deeper</button>${'</div>'.repeat(9)}</section>
    <p id="twin"><button>First twin</button></p><p id="twin"><button>Second twin</button></p><p id="own"><button>Own id</button></p><p id="n12345"><button>Made id</button></p>
    <x-box></x-box><x-box></x-box><iframe srcdoc="<p><button>Framed</button></p><button>Framed too</button>"></iframe><iframe id="pay" srcdoc="<button>Pay</button>"></iframe>
    <script>customElements.define('x-box', class extends HTMLElement { connectedCallback() { const n = document.querySelectorAll('x-box').length; this.attachShadow({ mode: 'open' }).innerHTML = '<p><button>Part ' + (this.previousElementSibling.localName === 'x-box' ? 2 : 1) + '</button></p>'; } });</script>`,
};
let server;
let browser;
const snaps = {};
before(async () => {
  server = createServer((q, r) => { if (FILES[q.url]) { r.setHeader('content-type', FILES[q.url]); r.end('%PDF-1.4'); return; } const css = q.url.endsWith('.css'); r.setHeader('content-type', `text/${css ? 'css' : 'html'}; charset=utf-8`); r.end(`${css ? '' : `<!doctype html><title>${q.url}</title>`}${PAGES[q.url] || ''}`); });
  await new Promise((ok) => { server.listen(0, '127.0.0.1', ok); });
  browser = await Browser.launch({ browser: process.env.TEST_BROWSER });
  await Promise.all(Object.keys(PAGES).filter((path) => !path.endsWith('.css')).map(async (path) => { const p = await browser.newPage(); await p.goto(`http://127.0.0.1:${server.address().port}${path}`); snaps[path] = await p.index(); if (/plain|drawn|mute/.test(path)) snaps[path === '/plain' ? 'plain' : `${path} plain`] = await p.index(true); }));
});
after(async () => { await browser.close(); server.close(); });

test('a file is not a web page, and whoever opens one hears that', async () => {
  const p = await browser.newPage();
  const at = (path) => `http://127.0.0.1:${server.address().port}${path}`;
  await p.goto(at('/bill.pdf'));
  assert.deepEqual((await p.index()).nodes.map((n) => n.t), ['This is a file (application/pdf), not a web page. What is in it cannot be read here.']);
  // For a plain reader there is nothing, as with Playwright. And the next page is a normal one again.
  assert.deepEqual((await p.index(true)).nodes, []);
  await p.goto(at('/plain'));
  assert.ok((await p.index()).nodes.length > 5);
  // Chrome does not even open what it can only save.
  if (browser.kind === 'chrome') await assert.rejects(p.goto(at('/all.zip')), /is a file to download, not a web page/);
  await p.close();
});

test('the way to an element leads to this one and to no other', async () => {
  const p = await browser.newPage();
  await p.goto(`http://127.0.0.1:${server.address().port}/alike`);
  const all = (await p.index()).nodes.filter((n) => n.k === 'control' && n.r === 'button');
  assert.deepEqual(all.map((n) => n.n), ['Card', 'Page', 'Deep', 'Deeper', 'First twin', 'Second twin', 'Own id', 'Made id', 'Part 1', 'Part 2', 'Framed', 'Framed too', 'Pay']);
  const ways = {};
  for (const n of all) {
    ways[n.n] = (await p.call('fingerprint', n.i)).css;
    assert.equal(await p.call('locate', ways[n.n]), n.i, `${n.n}: ${ways[n.n]}`);
  }
  assert.deepEqual([ways.Page, ways['Own id'], ways['First twin']], ['body > button', '#own > button', '#twin > button']);
  assert.match(ways['Made id'], /^p:nth-of-type\(4\) > button$/);
  assert.match(ways['Part 2'], /^x-box:nth-of-type\(2\) >>> p > button$/);
  assert.match(ways['Framed too'], /^iframe:nth-of-type\(1\) >>> body > button$/);
  assert.equal(ways.Pay, 'iframe#pay >>> button');
  assert.deepEqual([await p.call('locate', ''), await p.call('locate', 'p >>> button'), await p.call('locate', 'a[')], [0, 0, 0]);
  await p.close();
});

test('knows the columns of a table, also with merged cells, and leaves out the total', () => {
  assert.match(passages(snaps['/towers'], 'Which tower has the most floors?', 400), /ALL 6 rows[^\n]*\n- Floors: highest 1,030 \(Wide Hall\)/);
  assert.match(passages(snaps['/towers'], 'Which tower is the oldest?', 400), /- Opened: earliest March 9, 1971 \(Cone\)/);
});

test('compares cards that stand three to a row', () => {
  const text = passages(snaps['/shop'], 'What is the cheapest mug?', 500);
  assert.match(text, /ALL 36 rows[^\n]*\n- £: lowest £20\.00 \(Mug A0\)/);
  assert.match(passages(snaps['/shop'], 'Which mugs cost less than £22?', 500), /2 of 36 are less than £22: Mug A0 £20\.00; Mug F31 £21\.00/);
  assert.match(text, /rows that did not fit/);
});

test('finds the name in the row above when the numbers have a row of their own', () => {
  assert.match(passages(snaps['/news'], 'Which story has the most points?', 500), /- point: highest 99 points \([^)]*Story number eight\)|- point: highest \d+ points \([^)]*Story number/);
});

test('small pages are read as a whole, and normal questions are not compared', () => {
  assert.equal(passages(snaps['/small'], 'When is the refund desk open?'), '# Desk\nThe refund desk is open on Tuesdays.');
  assert.doesNotMatch(passages(snaps['/towers'], 'In which city is the Dome?', 400), /Worked out/);
  assert.match(passages(snaps['/towers'], 'In which city is the Dome?', 400), /Dome Lima/);
});

test('numbers and comparing words', () => {
  assert.deepEqual(['2,717', '1.299,00', '0.55', '-118', '−10', '1.71E7', '12,5'].map((x) => number(x)), [2717, 1299, 0.55, -118, -10, 17100000, 12.5]);
  assert.equal(number('1.299', true), 1299);
  assert.ok(Number.isNaN(number('3.4.5')));
  for (const q of ['the cheapest flight', 'the newest version', 'worst score', 'more than 5 rooms', 'under £20', 'the best one']) assert.match(q, MOST);
  for (const q of ['a request for the forest', 'my interests', 'test the guest list', 'over the bridge']) assert.doesNotMatch(q, MOST);
  assert.equal(compare({ rows: [{ bits: ['a 1'] }] }, 'most'), undefined);
});

test('sentences between commands are not commands', () => {
  assert.deepEqual(parse('Search PyPI for requests.\ntype 5 requests +enter').do.map((c) => c.verb), ['type']);
  assert.deepEqual(parse('Click 12\nType 13 Lisbon to Porto').do.map((c) => c.verb), ['click', 'type']);
  assert.deepEqual(parse('Find price list').do, [{ verb: 'find', value: 'price list' }]);
});

test('what something is called counts more than what stands in a field', () => {
  const nodes = [{ k: 'control', i: 1, p: -1, r: 'searchbox', n: 'Search', v: 'requests' }, { k: 'control', i: 2, p: -1, r: 'link', n: 'requests 2.34.2' }, { k: 'control', i: 3, p: -1, r: 'combobox', n: 'Sort', v: 'Price' }];
  assert.equal(seek({ nodes }, 'requests').i, 2);
  assert.equal(seek({ nodes }, 'Price').i, 3);
});

test('what the normal reader finds out by itself, and the plain one does not', () => {
  const tell = (s) => s.nodes.filter((n) => n.k === 'control').map((n) => `${n.r} ${n.n || '-'}${n.guess ? ` (${n.guess})` : ''}${n.hov ? ' hover' : ''}${n.s ? ` [${n.s}]` : ''}`);
  assert.deepEqual(tell(snaps['/plain']), ['button - (delete)', 'clickable - (hand swatch)', 'clickable Blue', 'button - (home)', 'button Remove hover', 'clickable Rename hover', 'clickable - (delete) hover', 'button Ghost', 'checkbox Gift [checked]', 'checkbox Express [not checked]', 'clickable - (delete)', 'button More [closed]']);
  assert.deepEqual(tell(snaps.plain), ['button -', 'clickable Blue', 'button home', 'button -', 'checkbox Gift [checked]', 'clickable Express', 'clickable -', 'button More']);
  assert.ok(!JSON.stringify(snaps).includes('Not yet to be read'));
  assert.ok(!snaps.plain.nodes.some((n) => n.x));
});

test('things to press that nobody gave a name', () => {
  const tell = (s) => s.nodes.filter((n) => n.k === 'control').map((n) => `${n.r} ${n.n || '-'}${n.guess ? ` (${n.guess})` : ''}${n.s ? ` [${n.s}]` : ''}`);
  assert.deepEqual(tell(snaps['/mute']), ['clickable - (dark switch)', 'clickable - (switch) [on]', 'clickable - (filter color red)', 'clickable - (save) [selected]', 'clickable - (icon)', 'clickable - (remove row)',
    'clickable - (rate 4)', 'button - (add bag)', 'clickable M [selected]', 'clickable Sunday [disabled]', 'button List [selected]', 'button Grid [off]', 'link Here']);
  // Without a name in the page the plain reader has none either, and no state that only a class name gives away.
  assert.ok(!snaps['/mute plain'].nodes.some((n) => n.guess || n.s?.length));
});

test('a card that can be pressed, and what can be pressed in it', () => {
  const { nodes } = snaps['/cards'];
  assert.deepEqual(nodes.filter((n) => n.k === 'control').map((n) => [n.r, n.n || n.guess, nodes[n.p]?.n]), [['clickable', 'Blue mug new', undefined], ['clickable', 'save', 'Blue mug new'], ['link', 'Green mug', undefined], ['clickable', 'fav', 'Green mug']]);
});

test('a menu that opens inside of its own button, and days that are only paler', () => {
  const { nodes } = snaps['/menus'];
  assert.deepEqual(nodes.filter((n) => n.k === 'control').map((n) => [n.r, n.n, ...(n.s || [])]), [
    ['clickable', 'Colour'], ['clickable', 'Size'], ['clickable', 'Small'], ['clickable', 'Large'], ['button', 'Sort by'], ['clickable', 'Newest'], ['clickable', 'Oldest'], ['link', 'Cart 3'],
    ['clickable', '4', 'marked as off'], ['clickable', '5', 'taken'], ['clickable', '6', 'selected'], ['clickable', '7'], ['clickable', 'Reviews', 'off'],
  ]);
});

/** The controls below a heading, each with its state. */
const under = (o, title) => o.nodes.filter((n, at) => n.k === 'control' && o.nodes[o.info[at].section]?.n === title).map((n) => [n.r, n.n, ...(n.s || [])].join(' '));

test('an <li> that gets pressed itself is a control, and still the item of its list', () => {
  const o = outline(snaps['/picks']);
  assert.deepEqual(under(o, 'Sort'), ['clickable Newest first', 'clickable Lowest price selected', 'clickable Best rated', 'clickable Shoes', 'clickable Paris France']);
  assert.deepEqual(under(o, 'Listener'), ['clickable Red', 'clickable Blue', 'clickable Small', 'clickable Large', 'clickable Size', 'clickable Colour', 'clickable Green', 'clickable Grey']);
  const items = o.nodes.map((n, at) => [n, o.info[at]]).filter(([n]) => n.r === 'clickable' && !['Size', 'Colour', 'Oil'].includes(n.n)).map(([n, me]) => o.nodes[me.item]?.r === 'item' && me.item);
  assert.ok(items.every(Boolean) && new Set(items).size === items.length, 'every one has an item of its own');
});

test('an <li> with another control in it, a long one, an empty one, or one that is only there to be read stays as it was', () => {
  const o = outline(snaps['/picks']);
  assert.deepEqual(under(o, 'Others'), ['link Home', 'button Remove', 'checkbox Salt not checked', 'clickable Oil', 'link Start']);
  const texts = o.nodes.filter((n) => n.k === 'text').map((n) => n.t);
  for (const t of ['Milk', 'You are here', 'Rain', 'Sun']) assert.ok(texts.includes(t), t);
});

test('a row that gets pressed itself keeps its cells', () => {
  const o = outline(snaps['/picks']);
  assert.deepEqual(under(o, 'Orders'), ['clickable Anna Berg', 'clickable Tom Hall', 'link Ida Lind']);
  assert.match(passages(snaps['/picks'], 'Which order has the highest sum?', 500), /Sum: highest \$35 \(Tom Hall\)/);
});

test('an <li> that was pressed is found again', async () => {
  const p = await browser.newPage();
  await p.goto(`http://127.0.0.1:${server.address().port}/picks`);
  const snap = await p.index();
  for (const name of ['Lowest price', 'Blue', 'Large', 'Tom Hall']) {
    const { i } = snap.nodes.find((n) => n.n === name);
    const print = { ...(await p.call('fingerprint', i)), kind: 'control' };
    assert.equal(print.name, name);
    assert.equal(spot(print, snap)?.i, i, name);
  }
  await p.close();
});

test('a page that asks for fonts and animations keeps going', () => {
  assert.match(JSON.stringify(snaps['/fonts'].nodes), /Ready 0/);
});

const names = (s) => s.nodes.filter((n) => n.k === 'control').map((n) => n.n);
const texts = (s) => s.nodes.filter((n) => n.k === 'text').map((n) => n.t);

test('reads the text that style sheets draw', () => {
  const want = ['× List', 'New: Coat', 'Bag (3)', '', 'Off', 'Paper', 'Star', 'Step', 'Var Name', 'Strong One', 'Weak Two', '* Must'];
  // Icons have no name for a plain reader. It gets the sign from the icon font, which says nothing.
  assert.deepEqual(names(snaps['/drawn plain']), want);
  assert.deepEqual(names(snaps['/drawn']).filter(Boolean), want.filter(Boolean));
  assert.match(texts(snaps['/drawn']).join(' '), /Home ?\/ ?Shop ?Wool/);
});

test('a tick, a cross or a dash alone in a cell is an answer', () => {
  assert.deepEqual(texts(snaps['/ticks']), ['Plan', 'Logs', 'Login', 'Backup', 'Seats', 'Basic', '✗', '✓', 'image: cross', '—', 'Pro', '✓', '✗', 'image: check', '?', '★★★★☆']);
});

test('style sheets that import others, and content that is folded away', () => {
  assert.deepEqual(texts(snaps['/imports']), ['Fourth']);
  assert.deepEqual(texts(snaps['/folded']), ['Open']);
});

test('labels stand apart, letters stay together', () => {
  assert.deepEqual([...names(snaps['/seams']), ...texts(snaps['/seams'])], ['Pope Leo Talks go on', 'See the list of parts, then order.', 'Hey']);
});
