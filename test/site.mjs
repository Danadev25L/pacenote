/** A small website full of the things that trip up agents. Used by the tests only. */
import { createServer } from 'node:http';

const page = (title, body) => `<!doctype html><html lang="en"><head><meta charset="utf-8"><title>${title}</title><style>
.row .del{display:none}.row:hover .del{display:inline}.sr{position:absolute;opacity:0;width:1px;height:1px}
.cover{position:fixed;inset:0;z-index:999;background:#fff}.list{border:1px solid}</style></head><body>${body}</body></html>`;

const PAGES = {
  '/packages': page('Packages', '<h1>Packages</h1><form action="/find"><input name="q" aria-label="Search packages"><button>Search</button></form>'),
  '/': page('Start', `<h1>Test shop</h1><nav><a href="/form">Form</a> <a href="/shop">Shop</a> <a href="/zoo">Zoo</a></nav><main><p>Open every day from 9 to 17. The phone number is 555 0199.</p></main>`),
  '/chart': page('Chart', '<h1>Sales</h1><canvas width="300" height="150"></canvas>'),
  '/form': page('Form', `<h1>Book a table</h1><form id="f" action="/booked" method="get">
    <label>Name <input name="who" required></label>
    <label for="mail">E-mail</label><input id="mail" name="mail" type="email" placeholder="you@example.com">
    <label>Guests <select name="guests"><option>1 guest</option><option>2 guests</option><option>3 guests</option></select></label>
    <label>Day <input name="day" type="date"></label>
    <label class="tick"><input class="sr" type="checkbox" name="window"> Table by the window</label>
    <label>Wishes <textarea name="wishes"></textarea></label>
    <button>Book now</button></form>`),
  '/zoo': page('Zoo', `<h1>Zoo</h1><p id="log">log:</p>
    <section><h2>Strict field</h2><input id="strict" aria-label="Only keys"></section>
    <section><h2>Phone</h2><input id="phone" aria-label="Phone"></section>
    <section><h2>City</h2><input id="city" aria-label="City" autocomplete="off"><div id="hits"></div></section>
    <section><h2>Size</h2><div id="size" role="combobox" aria-expanded="false" aria-label="Size" tabindex="0">Choose</div><ul id="sizes" class="list" role="listbox" hidden><li role="option">Small</li><li role="option">Medium</li><li role="option">Large</li></ul></section>
    <section><h2>Tasks</h2><ul id="tasks"><li class="row"><span>Buy milk</span> <button class="del" aria-label="Delete milk">x</button></li><li class="row"><span>Call Ana</span> <button class="del" aria-label="Delete call">x</button></li></ul></section>
    <section><h2>Drag</h2><div id="a" draggable="true" tabindex="0">Card A</div><div id="b" tabindex="0">Bin</div></section>
    <section><h2>Late</h2><button id="late">Load prices</button><div id="prices"></div></section>
    <section><h2>Dead</h2><button id="dead">Does nothing</button><button disabled>Switched off</button></section>
    <section><h2>Ask</h2><button id="ask">Remove everything</button></section>
    <section><h2>File</h2><input type="file" id="file" aria-label="Your photo"></section>
    <section><h2>Rows</h2><div id="again"><button>Renew</button></div></section>
    <section><h2>Shifty</h2><div class="shifty"><button>Fewer</button><button>More</button><button class="late">Gone</button></div></section>
    <section><h2>Lid</h2><div class="half"><div class="under"><button id="half">Half covered</button><span class="in"><button id="below">Below it</button></span></div><div class="lid"><button>Lid</button></div></div>
    <div class="fly"><div class="wing"><button>Fly</button><p><button id="wing">Wing</button></p></div><div class="nest"><button id="nest">Nest</button><span class="in"><button id="egg">Egg</button></span></div></div></section>
    <section><h2>Mute</h2><style>.sw{width:44px;height:24px;border-radius:12px;background:#bbb;cursor:pointer}.sw.on{background:#2a4}</style>Night light <div class="sw" data-do="night"></div></section>
    <section><h2>Repair</h2><style>.drop{position:relative;width:180px;height:28px;cursor:pointer;background:#eee}.drop .list{display:none;position:absolute;top:30px;left:0;width:180px;background:#fff;z-index:3}.drop.open .list{display:block}</style><div class="drop" id="drop"><span>What is broken?</span><div class="list"><div>New zip</div><div>Hole in knitwear</div><div>Lining of a coat</div></div></div><p id="broken">nothing</p><br><br><br><br></section>
    <section><h2>Frame</h2><iframe title="Little" srcdoc="<button onclick='parent.log(&quot;framed&quot;)'>Inside</button>"></iframe></section>
    <style>.half{position:relative;height:90px}#half{display:block;width:120px;height:40px}.under .in{display:none}.under:hover .in{display:block}.lid{position:absolute;left:30px;top:0;width:60px;height:30px;z-index:5}
      .fly{position:relative;height:120px}.wing{position:absolute;left:0;top:0;width:80px;height:30px;overflow:hidden;z-index:6;background:#fff}.wing:hover{width:300px;height:110px}.wing p{margin:4px 0}.nest{position:absolute;left:10px;top:60px;width:200px}.nest .in{display:none}.nest:hover .in{display:inline}
    .shifty{display:flex;width:400px;justify-content:flex-end}.shifty button{width:60px}.shifty .late{display:none}.shifty:hover .late{display:block}</style>
    <script>
      const $ = (id) => document.getElementById(id); const log = (s) => { $('log').textContent += ' ' + s + ';'; };
      $('strict').addEventListener('keydown', (e) => { if (e.key.length === 1) { e.preventDefault(); $('strict').value += e.key; } });
      $('strict').addEventListener('beforeinput', (e) => { if (e.inputType === 'insertText' && (e.data || '').length > 1) e.preventDefault(); });
      $('phone').addEventListener('input', () => { const d = $('phone').value.replace(/\\D/g, '').slice(0, 7); $('phone').value = d.length > 3 ? d.slice(0, 3) + '-' + d.slice(3) : d; });
      const cities = ['Lisbon', 'Lima', 'Lille', 'Oslo'];
      $('city').addEventListener('input', () => { setTimeout(() => { $('hits').innerHTML = $('city').value ? cities.filter((c) => c.toLowerCase().startsWith($('city').value.toLowerCase())).map((c) => '<div class="hit">' + c + ', ' + (c === 'Lisbon' ? 'Portugal' : 'far away') + '</div>').join('') : ''; for (const h of document.querySelectorAll('.hit')) h.onclick = () => { $('city').value = h.textContent; $('hits').innerHTML = ''; log('city ' + h.textContent); }; }, 80); });
      $('size').onclick = () => { const open = $('sizes').hidden; $('sizes').hidden = !open; $('size').setAttribute('aria-expanded', open); };
      for (const o of document.querySelectorAll('#sizes li')) o.onclick = () => { $('size').textContent = o.textContent; $('sizes').hidden = true; $('size').setAttribute('aria-expanded', false); log('size ' + o.textContent); };
      for (const d of document.querySelectorAll('.del')) d.onclick = () => { d.closest('li').remove(); log('deleted'); };
      $('a').addEventListener('dragstart', (e) => { e.dataTransfer?.setData('text', 'a'); }); $('b').addEventListener('dragover', (e) => e.preventDefault()); $('b').addEventListener('drop', (e) => { e.preventDefault(); log('dropped'); });
      $('half').onclick = () => log('half'); $('below').onclick = () => log('below'); $('wing').onclick = () => log('wing'); $('nest').onclick = () => log('nest'); $('egg').onclick = () => log('egg'); document.querySelector('.lid button').onclick = () => log('lid');
      $('late').onclick = () => { setTimeout(() => { $('prices').innerHTML = '<table><tr><th>Tea</th><td>$3</td></tr><tr><th>Cake</th><td>$5</td></tr></table>'; }, 400); };
      $('ask').onclick = () => { if (confirm('Really remove everything?')) log('removed'); };
      $('file').onchange = () => log('file ' + $('file').files[0]?.name);
      document.addEventListener('click', (e) => { const s = e.target.closest('[data-do]'); if (s) { s.classList.toggle('on'); log(s.dataset.do + ' ' + s.classList.contains('on')); } });
      $('drop').onclick = (e) => { const d = e.target.closest('.list div'); if (d) { $('drop').firstChild.textContent = d.textContent; $('broken').textContent = d.textContent; } $('drop').classList.toggle('open'); };
      window.log = log; for (const b of document.querySelectorAll('.shifty button')) for (const t of ['mousedown', 'click']) b.addEventListener(t, () => log(t + ' ' + b.textContent));
      let turns = 0; const renew = () => { $('again').innerHTML = '<button>Renew</button><i>' + (++turns) + '</i>'; $('again').firstChild.onclick = renew; }; renew();
    </script>`),
  '/busy': page('Busy', `<h1>Busy</h1><button id="go">Load prices</button><p id="prices"></p><script>
      const go = document.getElementById('go');
      go.onmousedown = () => { const end = performance.now() + 250; while (performance.now() < end); };
      go.onclick = () => { setTimeout(() => { document.getElementById('prices').textContent = 'Tea $3'; }, 400); };
    </script>`),
  '/restless': page('Restless', `<h1>Never still</h1><div id="sky" style="position:relative;height:60px">${'<i style="position:absolute;width:4px;height:4px;background:red"></i>'.repeat(20)}</div>
    <p>Rate: <b id="rate">$50.00</b></p><button onclick="this.after(' pressed')">Press</button> <button id="write">Write</button><p id="answer"></p> <button id="count">Count</button> <b id="people">0</b> people
    <script>
      const $ = (id) => document.getElementById(id); let t = 0;
      setInterval(() => { t++; document.querySelectorAll('#sky i').forEach((d, i) => { d.style.left = 200 + 150 * Math.sin(t / 20 + i) + 'px'; }); }, 16);
      setInterval(() => { $('rate').innerHTML = '$' + (50 + Math.random()).toFixed(2); }, 60);
      $('write').onclick = () => { let n = 0; const w = setInterval(() => { $('answer').textContent += ' word' + (++n); if (n === 60) { clearInterval(w); $('answer').textContent += ' the end.'; } }, 80); };
      $('count').onclick = () => { let n = 0; const w = setInterval(() => { $('people').textContent = n += 100; if (n === 8000) clearInterval(w); }, 30); };
    </script>`),
  '/todo': page('To do', `<h1>To do</h1><input id="new" aria-label="New task"><ul id="list"></ul><script>
      document.getElementById('new').onkeydown = (e) => { if (e.key !== 'Enter' || !e.target.value) return; document.getElementById('list').insertAdjacentHTML('beforeend', '<li><input type="checkbox" aria-label="Done"> <span>' + e.target.value + '</span></li>'); fetch('/todo/' + encodeURIComponent(e.target.value), { method: 'POST' }); e.target.value = ''; };
    </script>`),
  '/shop': page('Shop', `<div class="cover" id="cookies" role="dialog" aria-label="Cookies"><p>We use cookies.</p><button onclick="this.parentElement.remove()">Accept</button></div>
    <h1>Shop</h1><ul>${[['tea', 'Green tea', 4], ['cup', 'Blue cup', 9], ['pot', 'Tea pot', 25], ['tin', 'Tea tin', 6]].map(([id, n, p]) => `<li><h3><a href="/item/${id}">${n}</a></h3><span>$${p}.00</span> <button onclick="fetch('/add/${id}',{method:'POST'}).then(()=>{document.getElementById('n').textContent=Number(document.getElementById('n').textContent)+1})">Add to cart</button></li>`).join('')}</ul>
    <p>Cart: <b id="n">0</b></p><a href="/cart">Go to cart</a>`),
};

const FOUND = [['requests-toolbelt', '1.0.0', '2023-05-01 04:11', 'A toolbelt for requests'], ['requests', '2.34.2', '2026-05-14 22:25', 'Python HTTP for humans'], ['Flask-Login', '0.7.1', '2025-10-30 14:53', 'User sessions for Flask'], ['Flask', '3.1.3', '2026-02-19 08:00', 'A simple framework for the web'], ['Flask Admin', '2.0.2', '2026-01-02 09:09', 'An admin page']];
const PRICES = { 123: '10.00', 456: '99.00', pot: '25.00', cup: '9.00', bowl: '12.50' };

const shelf = (goods, add) => `<h1>Tea room</h1><ul>${goods.map(([id, n, p]) => `<li><h3><a href="/item/${id}">${n}</a></h3><span>$${p}.00</span> <button onclick="fetch('/add/${id}',{method:'POST'}).then(()=>{document.getElementById('n').textContent=Number(document.getElementById('n').textContent)+1})">${add}</button></li>`).join('')}</ul><p>Cart: <b id="n">0</b></p><a href="/cart">Go to cart</a>`;

/** A page with far more on it than anyone wants to read. */
const BIG = page('Big', `<h1>Everything</h1>${Array.from({ length: 24 }, (_, a) => `<section><h2>Department ${a + 1}</h2><p>About department ${a + 1}: we have been here for many years and we like what we do, come and see us.</p><ul>${Array.from({ length: 18 }, (__, b) => `<li><a href="/item/d${a + 1}-${b + 1}">Product ${a + 1}-${b + 1}</a> <span>$${a + b + 1}.00</span></li>`).join('')}</ul></section>`).join('')}<section><h2>Help</h2><p>The refund desk is open from 10 to 12 on Tuesdays.</p><a href="/booked?who=refund">Refund form</a></section>`);

export async function testSite() {
  let cart = [];
  /** What the tests can change while the site is running. */
  const now = { goods: [['tea', 'Green tea', 4], ['cup', 'Blue cup', 9], ['pot', 'Tea pot', 25], ['tin', 'Black tea', 6]], add: 'Add to cart', notes: ['Milk', 'Bread'], todo: [], check: 2500, gone: '' };
  const seen = [];
  const server = createServer((q, r) => {
    const u = new URL(q.url, 'http://x');
    seen.push(`${q.method} ${q.url}`);
    r.setHeader('content-type', 'text/html; charset=utf-8');
    if (u.pathname === now.gone) { r.statusCode = 404; r.end(page('Not found', '<h1>Not found</h1>')); return; }
    if (u.pathname.startsWith('/add/')) { cart.push(u.pathname.slice(5)); r.end('ok'); return; }
    if (u.pathname.startsWith('/item/')) { const id = u.pathname.slice(6); r.end(page(id, `<h1>${id}</h1><p>Made in Porto. Weight 120 g.</p><button onclick="fetch('/add/${id}',{method:'POST'}).then(()=>location.href='/cart')">Add to cart</button>`)); return; }
    if (u.pathname === '/cart') { r.end(page('Cart', `<h1>Your cart</h1><ul>${cart.map((c) => `<li>${c}</li>`).join('')}</ul><p>${cart.length} items</p><form action="/paid" method="post"><button>Pay now</button></form>`)); return; }
    if (u.pathname === '/paid') { r.end(page('Paid', '<h1>Thank you</h1>')); cart = []; return; }
    if (u.pathname === '/booked') { r.end(page('Booked', `<h1>Booked</h1><ul>${[...u.searchParams].map(([k, v]) => `<li>${k}: ${v.replace(/[<&]/g, '')}</li>`).join('')}</ul>`)); return; }
    if (u.pathname === '/room') { r.end(page('Tea room', shelf(now.goods, now.add))); return; }
    // A website that has a look at its visitors first.
    if (u.pathname === '/find' && !u.searchParams.has('ok')) { r.end(page('One moment', `<p>One moment, please.</p><script>setTimeout(() => location.replace(location.href + "&ok=1"), ${now.check})</script>`)); return; }
    if (u.pathname === '/find') { r.end(page('Results', `<h1>Results</h1><ul>${FOUND.filter(([n]) => n.toLowerCase().includes(u.searchParams.get('q').toLowerCase())).map(([n, , d, t]) => `<li><a href="/package/${encodeURIComponent(n)}"><h3>${n} <span>${d}</span></h3><p>${t}</p></a></li>`).join('')}</ul>`)); return; }
    if (u.pathname.startsWith('/package/')) { const [n, v] = FOUND.find((x) => x[0] === decodeURIComponent(u.pathname.slice(9))); r.end(page(n, `<h1>${n}</h1><p>Newest version: <b>${v}</b></p>`)); return; }
    if (u.pathname === '/big') { r.end(BIG); return; }
    if (u.pathname === '/away') { r.statusCode = 302; r.setHeader('location', `http://localhost:${server.address().port}/`); r.end(); return; }
    if (u.pathname.startsWith('/erase/')) { now.notes = now.notes.filter((x) => x !== decodeURIComponent(u.pathname.slice(7))); r.end('ok'); return; }
    if (u.pathname === '/notes') { r.end(page('Notes', `<h1>Notes</h1><a href="/away">Partner</a><ul>${now.notes.map((x) => `<li><span>${x}</span> <button aria-label="Trash ${x}" onclick="if(confirm('Delete this note for good?'))fetch('/erase/${x}',{method:'POST'}).then(()=>this.closest('li').remove())">x</button></li>`).join('')}</ul>`)); return; }
    if (u.pathname.startsWith('/todo/')) { now.todo.push(decodeURIComponent(u.pathname.slice(6))); r.end('ok'); return; }
    if (PRICES[u.pathname.slice(9)]) { r.end(page('Product', `<h1>Product ${u.pathname.slice(9)}</h1><p>Price: £${PRICES[u.pathname.slice(9)]}</p><a href="/">Start</a>`)); return; }
    if (u.pathname === '/set') { r.end(page('Settings', `<h1>Settings</h1><label><input type="checkbox" onchange="fetch('/tick/'+this.checked,{method:'POST'})" ${now.tick ? 'checked' : ''}> Newsletter</label>`)); return; }
    if (u.pathname.startsWith('/tick/')) { now.tick = u.pathname.endsWith('true'); r.end('ok'); return; }
    if (u.pathname === '/silent') return; // never answers
    if (u.pathname === '/broken') { r.statusCode = 500; r.end(page('Broken', '<h1>Broken</h1>')); return; }
    const body = PAGES[u.pathname];
    r.statusCode = body ? 200 : 404;
    r.end(body || page('Not found', '<h1>Not found</h1>'));
  });
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  return { url: `http://127.0.0.1:${server.address().port}`, seen, now, cart: () => cart, reset: () => { cart = []; seen.length = 0; }, close: () => new Promise((ok) => { server.closeAllConnections?.(); server.close(ok); }) };
}
