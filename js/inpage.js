/**
 * This function runs INSIDE the web page. Its source text is sent to the browser,
 * so it may not use anything from outside itself.
 *
 * It turns the page into a small tree: controls you can use, texts, headings and
 * the boxes that hold them. Every control gets a number that stays the same for
 * as long as the element lives, so an agent can keep using numbers it saw before.
 */
function pageScript() {
  if (window.__pacenote) return;
  const D = document;

  // ---------------------------------------------------------------- listening in

  /** Elements that got a click listener. Plain divs often turn out to be buttons. */
  const clickers = new WeakSet();
  const CLICKY = new Set(['click', 'mousedown', 'mouseup', 'pointerdown', 'pointerup', 'touchstart', 'touchend']);
  const realAdd = EventTarget.prototype.addEventListener;
  EventTarget.prototype.addEventListener = function addEventListener(type, fn, options) {
    if (fn && CLICKY.has(type) && this && this.nodeType === 1) clickers.add(this);
    return realAdd.call(this, type, fn, options);
  };

  /** Message boxes would freeze the page, so they are answered and written down. */
  const said = [];
  let answerYes = true;
  /** Questions that must not be answered with yes before a person has agreed. */
  let refuse = null;
  window.alert = (m) => { said.push({ kind: 'alert', text: clean(m) }); };
  window.confirm = (m) => { const held = Boolean(refuse?.test(clean(m))); said.push({ kind: 'confirm', text: clean(m), answer: answerYes && !held, held }); return answerYes && !held; };
  window.prompt = (m, d) => { said.push({ kind: 'prompt', text: clean(m), answer: d ?? '' }); return answerYes ? d ?? '' : null; };
  window.print = () => {};

  /** Everything stays in one tab: links that want a new tab open in this one. */
  window.open = (url) => { if (url) location.href = String(new URL(url, location.href)); return window; };
  realAdd.call(D, 'click', (e) => {
    const a = e.target?.closest?.('a[target],area[target],form[target]');
    if (a && a.target && a.target !== '_self') a.removeAttribute('target');
  }, true);

  /**
   * Typing often starts a search only a moment later, through a timer. Timers that an action
   * sets off are remembered, so the host waits for exactly those and no longer.
   */
  let marked = -1e9;
  const due = new Map();
  /** An action counts from the moment the page hears of it. If the computer has much to do, that is long after `mark`. */
  const begin = () => { marked = performance.now(); };
  const heard = (e) => { if (e.isTrusted) begin(); };
  for (const [set, clear] of [['setTimeout', 'clearTimeout'], ['setInterval', 'clearInterval']]) {
    const [start, stop] = [window[set], window[clear]];
    Object.assign(window, {
      [set](fn, ms, ...rest) {
        const id = start.call(window, fn, ms, ...rest);
        const now = performance.now();
        if (ms > 15 && ms <= 1500 && now - marked < 120) due.set(id, now + Number(ms));
        return id;
      },
      [clear](id) { due.delete(id); return stop.call(window, id); },
    });
  }
  const dueIn = () => { const now = performance.now(); let t = 0; for (const [id, at] of due) { if (at < now - 30) due.delete(id); else t = Math.max(t, at - now + 10); } return t; };

  /**
   * What the next press is meant for. If it would hit something else, it is stopped before the
   * page hears of it, because nothing may be pressed by mistake.
   */
  let aim = null;
  function isMeant(e) {
    const { el } = aim;
    const path = e.composedPath();
    return path.includes(el) || el.contains(e.target) || path.some((x) => x.localName === 'label' && x.control === el) || (el.localName === 'label' && path.includes(el.control))
      || (path.length > 0 && e.target.contains?.(el) && getComputedStyle(el).pointerEvents === 'none');
  }
  function onPress(e) {
    if (!aim || !e.isTrusted) return;
    aim.hit ??= isMeant(e);
    if (!aim.hit) { e.stopImmediatePropagation(); e.preventDefault(); }
  }
  const guarded = new WeakSet();
  function guard(w) {
    if (!w || guarded.has(w)) return;
    guarded.add(w);
    for (const t of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click', 'dblclick', 'keydown', 'input', 'change']) realAdd.call(w, t, heard, true);
    for (const t of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click', 'dblclick']) realAdd.call(w, t, onPress, true);
  }
  guard(window);

  /**
   * When did the page last change? Lets the host wait until the page is calm. On some pages something
   * moves all the time, such as a ticker or dots that fly around. After a few seconds of that it does
   * not count any more, unless its text gets longer than it ever was: then somebody is still writing.
   */
  let lastChange = performance.now();
  const moves = new WeakMap();
  const size = (nodes) => { let n = 0; for (const x of nodes) n += x.textContent?.length || 0; return n; };
  const watch = () => new MutationObserver((list) => {
    const now = performance.now();
    if (D.readyState === 'loading') { lastChange = now; return; }
    for (const { type, target, addedNodes, removedNodes, oldValue } of list) {
      let m = moves.get(target);
      if (!m || now - m.at > 500) moves.set(target, m = { since: now, size: 0, most: type === 'characterData' ? oldValue.length : 0 });
      m.at = now;
      if (type === 'characterData') m.size = target.data.length;
      if (type === 'childList') m.size += size(addedNodes) - size(removedNodes);
      const longer = m.size > m.most;
      if (longer) m.most = m.size;
      const old = (x) => { const o = moves.get(x); return Boolean(o) && now - o.at <= 500 && now - o.since > (type === 'attributes' ? 2000 : 4000); };
      if (longer || !(old(target) || old(target.parentNode))) lastChange = now;
    }
  }).observe(D, { subtree: true, childList: true, attributes: true, characterData: true, characterDataOldValue: true });
  watch();

  // -------------------------------------------------------------------- numbers

  const numbers = new WeakMap();
  /** Open menus that lie inside of what opens them, see hangingOut. */
  const loose = new WeakSet();
  const elements = new Map();
  let nextNumber = 1;
  // Texts are never shown with a number, so they count somewhere else and keep the others short.
  let nextText = 1e6;
  function numberOf(el, text = false) {
    let n = numbers.get(el);
    if (!n || (n >= 1e6 && !text)) { n = text ? nextText++ : nextNumber++; numbers.set(el, n); elements.set(n, new WeakRef(el)); }
    return n;
  }
  function elementOf(n) {
    const el = elements.get(n)?.deref();
    return el && el.isConnected ? el : null;
  }

  // --------------------------------------------------------------------- tables

  const SKIP = new Set(['script', 'style', 'template', 'noscript', 'head', 'meta', 'link', 'title', 'base', 'param', 'source', 'track', 'col', 'colgroup', 'datalist']);
  const TAG_ROLE = {
    button: 'button', summary: 'button', textarea: 'textbox', option: 'option', nav: 'navigation', main: 'main',
    aside: 'complementary', ul: 'list', ol: 'list', menu: 'list', li: 'listitem', table: 'table', tr: 'row', td: 'cell',
    th: 'columnheader', dialog: 'dialog', fieldset: 'group', article: 'article', h1: 'heading', h2: 'heading',
    h3: 'heading', h4: 'heading', h5: 'heading', h6: 'heading', progress: 'progressbar', meter: 'meter', output: 'status',
    canvas: 'canvas', video: 'video', audio: 'audio', iframe: 'iframe', search: 'search',
  };
  const INPUT_ROLE = {
    button: 'button', submit: 'button', reset: 'button', image: 'button', checkbox: 'checkbox', radio: 'radio',
    range: 'slider', number: 'spinbutton', search: 'searchbox', password: 'password', file: 'file', color: 'color',
    date: 'date', time: 'time', 'datetime-local': 'datetime', month: 'month', week: 'week',
  };
  const CONTROL = new Set(['button', 'link', 'textbox', 'searchbox', 'password', 'combobox', 'listbox', 'checkbox', 'radio', 'switch',
    'slider', 'spinbutton', 'tab', 'menuitem', 'menuitemcheckbox', 'menuitemradio', 'option', 'treeitem', 'gridcell', 'file', 'color',
    'date', 'time', 'datetime', 'month', 'week', 'scrollbar', 'clickable']);
  const FIELD = new Set(['textbox', 'searchbox', 'password', 'combobox', 'spinbutton', 'slider', 'date', 'time', 'datetime', 'month', 'week', 'color', 'file', 'listbox']);
  const BOX = new Set(['navigation', 'main', 'complementary', 'banner', 'contentinfo', 'form', 'search', 'region', 'dialog', 'alertdialog',
    'alert', 'status', 'list', 'listitem', 'table', 'grid', 'row', 'group', 'radiogroup', 'article', 'menu', 'menubar', 'tablist', 'tabpanel',
    'toolbar', 'tree', 'listbox', 'feed', 'log', 'tooltip', 'treegrid']);

  /** What a picture-only button most likely means, judged by its file or class name. */
  const ICONS = [
    [/trash|garbage|\bbin\b|delete|remove/, 'delete'], [/cart|basket|\bbag\b|minicart/, 'cart'], [/wish|heart|favou?rite|\blike\b/, 'favorite'],
    [/magnif|search|loupe|\blens\b/, 'search'], [/\bgear\b|\bcogs?\b|setting|preference/, 'settings'],
    [/hamburger|\bbars\b|\bmenu\b|sandwich/, 'menu'], [/ellipsis|kebab|overflow|more-(vert|horiz)|\bdots\b/, 'more'],
    [/\bclose\b|dismiss|\btimes\b|\bcross\b|(^|[\s_-])x([\s_-]|$)/, 'close'], [/pencil|\bedit\b|\bpen\b/, 'edit'],
    [/chevron-?left|arrow-?left|\bprev(ious)?\b|\bback\b/, 'previous'], [/chevron-?right|arrow-?right|\bnext\b|forward/, 'next'],
    [/chevron-?down|arrow-?down|caret|expand|dropdown/, 'open'], [/chevron-?up|arrow-?up|collapse/, 'up'],
    [/\bplus\b|\badd\b|increment|increase/, 'add'], [/\bminus\b|subtract|decrement|decrease/, 'less'],
    [/calendar|datepicker/, 'calendar'], [/\bclock\b/, 'time'], [/avatar|\buser\b|account|profile|person/, 'account'],
    [/\bbell\b|notif/, 'notifications'], [/\bstar\b|rating/, 'star'], [/\bshare\b/, 'share'], [/download/, 'download'], [/upload/, 'upload'],
    [/\bprint/, 'print'], [/filter|funnel/, 'filter'], [/\bsort\b/, 'sort'], [/\bplay\b/, 'play'], [/pause/, 'pause'], [/\beye\b|visib/, 'show'],
    [/\block\b/, 'lock'], [/globe|language|locale/, 'language'], [/envelope|\bmail\b|email/, 'mail'], [/phone|\btel\b/, 'phone'],
    [/\bpin\b|marker|location|\bmap\b/, 'location'], [/question|\bhelp\b/, 'help'], [/\binfo\b/, 'info'], [/copy|clipboard/, 'copy'],
    [/refresh|reload|\bsync\b/, 'refresh'], [/log-?out|sign-?out/, 'log out'], [/log-?in|sign-?in/, 'log in'], [/\bhome\b|house/, 'home'],
    [/reply/, 'reply'], [/retweet|repost/, 'repost'], [/\bflag\b|report/, 'report'], [/\bcheck\b|tick/, 'check'], [/logo/, 'logo'],
  ];
  const SIGNS = { '×': 'close', '✕': 'close', '✖': 'close', '✗': 'close', x: 'close', '+': 'add', '-': 'less', '−': 'less', '–': 'less',
    '<': 'previous', '‹': 'previous', '«': 'previous', '←': 'previous', '>': 'next', '›': 'next', '»': 'next', '→': 'next', '☰': 'menu', '≡': 'menu',
    '⋮': 'more', '…': 'more', '...': 'more', '⋯': 'more', '♥': 'favorite', '♡': 'favorite', '★': 'star', '☆': 'star', '🔍': 'search', '🗑': 'delete', '▾': 'open', '▼': 'open' };

  /** Signs that say something even when they stand alone: ticks, crosses, stars, faces. */
  const TELLING = /(?![©®™‼⁉ℹ↔-↪▪▫▶◀◻-◾])[\p{Extended_Pictographic}✓✕✗✘☆]/u;

  // -------------------------------------------------------------------- reading

  let styles = new Map();
  function styleOf(el) {
    let s = styles.get(el);
    if (!s) {
      const c = getComputedStyle(el);
      s = { display: c.display, visibility: c.visibility, cursor: c.cursor, opacity: c.opacity, position: c.position, z: c.zIndex, folded: c.contentVisibility === 'hidden' };
      styles.set(el, s);
    }
    return s;
  }
  const isHidden = (el) => { const s = styleOf(el); return s.display === 'none' || s.visibility === 'hidden' || s.visibility === 'collapse'; };
  const isBlock = (el) => !/^inline|^contents|^ruby|^none/.test(styleOf(el).display);
  /** Labels and badges stand apart on the screen, also when there is no space between them in the code. This sign marks such places. */
  const SEAM = '\u2060';
  const apartAs = (el, s) => (s.trim().length > 1 && /^inline-/.test(styleOf(el).display) ? SEAM + s + SEAM : s);
  /** Also takes out the signs that would steer a terminal or turn the direction of a text. */
  const clean = (s) => String(s ?? '').replace(/\u2060+(?=\s*[,.;:!?)\]%’”])/g, '').replace(/[\s\u0000-\u001f\u007f-\u00a0\u200b-\u200f\u202a-\u202e\u2060\u2066-\u2069\ufeff]+/g, ' ').trim();
  const cut = (s, n) => (s.length > n ? s.slice(0, n - 1).trimEnd() + '…' : s);
  /** Icon fonts spell the icon out ("calendar_today"), but people see a picture. */
  const isGlyph = (el) => /material-(icons|symbols)|\bfa-ligature\b/.test(el.getAttribute('class') || '');

  // Style sheets can write too: "×" before a button, "New: " before a title. People read it, so it belongs to the text.

  /** The style rules that matter here, those for `:hover`, `::before` and `::after`. Read once for each reading. */
  let sheets = new Map();
  function rulesOf(root) {
    let found = sheets.get(root);
    if (found) return found;
    sheets.set(root, found = []);
    found.whole = true;
    let left = 20000;
    const on = (media) => !media || matchMedia(media).matches;
    const visit = (list, above, low) => {
      for (const r of list) {
        if (left-- < 0) return;
        const own = r.selectorText;
        if (own === undefined ? !on(r.media?.mediaText) || (r.type === 12 && !CSS.supports(r.conditionText)) : false) continue;
        const selector = own === undefined ? above : !above ? own : own.includes('&') ? own.replace(/&/g, `:is(${above})`) : `:is(${above}) ${own}`;
        if (r.style && selector && /:hover|:before|:after/.test(selector)) found.push({ selector, style: r.style, low });
        if (r.styleSheet) read(r.styleSheet, low);
        else if (r.cssRules?.length) visit(r.cssRules, selector, low || /Layer/.test(r.constructor.name));
      }
    };
    const read = (sheet, low = false) => {
      try { if (!sheet.disabled && on(sheet.media?.mediaText)) visit(sheet.cssRules, '', low); } catch { found.whole = false; /* a sheet from another site */ }
    };
    for (const sheet of [...(root.styleSheets ?? []), ...(root.adoptedStyleSheets ?? [])]) read(sheet);
    return found;
  }
  /** Commas split a list of selectors, but not inside of brackets. */
  const apart = (selector) => selector.match(/(?:\\[^]|\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\)|\[[^\]]*\]|[^,([])+/g) ?? [];
  const weight = (selector) => (selector.match(/#[\w-]/g) ?? []).length * 1e4 + (selector.match(/\.[\w\\-]|\[|[^:]:(?!is\(|not\(|where\()[\w-]/g) ?? []).length * 100 + (selector.match(/(?:^|[\s>+~(])[a-z]/gi) ?? []).length;

  /** Do signs that only an icon font can draw count as text? For people they are pictures, but other agents get to see them. */
  let glyphs = false;
  /** The words in a `content` value. Pictures and numbering are no words. */
  function wordsOf(content, el, own) {
    let s = '';
    for (const [t] of String(content).matchAll(/"(?:[^"\\]|\\[^])*"|'(?:[^'\\]|\\[^])*'|\/|[\w-]+(?:\((?:[^()"']|"(?:[^"\\]|\\[^])*"|'(?:[^'\\]|\\[^])*'|\((?:[^()]|\([^()]*\))*\))*\))?/g)) {
      if (t === '/') s = ''; // what comes next says the same in words
      else if (t[0] === '"' || t[0] === "'") s += t.slice(1, -1).replace(/\\(?:([0-9a-f]{1,6})\s?|\n|([^]))/gi, (_, hex, c) => (hex ? String.fromCodePoint(Math.min(parseInt(hex, 16), 0x10ffff)) : c ?? ''));
      else if (t.startsWith('attr(')) s += el?.getAttribute(/[\w-]+/.exec(t.slice(5))?.[0] ?? '') ?? '';
      else if (t.startsWith('var(')) {
        const [, name, other] = /^var\(\s*(--[^\s,)]+)\s*,?([^]*)\)$/.exec(t) ?? [];
        if (name && el) s += wordsOf(own?.(name) || getComputedStyle(el).getPropertyValue(name) || other, el);
        else if (!el) s += '?';
      } else if (/^(counters?\(|none|normal)/.test(t)) return '';
    }
    return glyphs ? s : s.replace(/[\ue000-\uf8ff\u{f0000}-\u{10ffff}]/gu, '');
  }

  /** Is there something to see: words, a number, or a picture that is as big as its style says? */
  function draws(get) {
    const content = get('content');
    if (!content || /^(none|normal)$/.test(content) || get('display') === 'none') return false;
    return !/^\s*(""|'')\s*$/.test(content) || ['width', 'height'].every((k) => !/^(0(px)?|auto|)$/.test(get(k)));
  }

  /** Works out what stands before and after the elements of a page, for browsers that do not tell. */
  function pencil(rules, root) {
    const plan = new Map();
    const parts = ['content', 'display', 'visibility', 'opacity', 'position', 'float', 'width', 'height'];
    const all = [];
    // Icon fonts bring thousands of rules, one for each picture, and a page needs only a few of them.
    const classes = new Set();
    for (const el of root.querySelectorAll('[class]')) for (const c of el.classList) classes.add(c);
    const idle = (selector) => (selector.replace(/\[[^\]]*\]/g, '').replace(/\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\)/g, '').match(/\.(?:[\w-]|[^\x00-\x7f]|\\[^\da-f\s])+(?![\\\w-])/gi) ?? []).some((c) => !classes.has(c.slice(1).replace(/\\/g, '')));
    rules.forEach(({ selector, style, low }, order) => {
      const set = parts.filter((k) => style.getPropertyValue(k));
      if (set.length) for (const one of apart(selector)) {
        const [end, side] = /::?(before|after)\s*$/.exec(one) ?? [];
        if (!end || idle(one)) continue;
        const bare = one.slice(0, -end.length).trimStart();
        all.push({ find: /(^|[\s>+~])$/.test(bare) ? `${bare}*` : bare, side, set, style, says: draws((k) => style.getPropertyValue(k)), rank: (low ? 0 : 1e14) + weight(bare) * 1e6 + order });
      }
    });
    // First the rules that write something. Of the others only those count that touch the same elements.
    for (const writes of [true, false]) for (const r of all) {
      if (r.says !== writes || (!writes && !plan.size)) continue;
      let n = 0;
      try {
        for (const el of root.querySelectorAll(r.find)) {
          if (n++ > 3000) break;
          let both = plan.get(el);
          if (!both) { if (!writes) continue; plan.set(el, both = { before: {}, after: {} }); }
          for (const k of r.set) {
            const rank = r.rank + (r.style.getPropertyPriority(k) ? 1e15 : 0);
            if (!(both[r.side][k]?.rank > rank)) both[r.side][k] = { rank, style: r.style };
          }
        }
      } catch { /* a selector this browser does not know */ }
    }
    return plan;
  }

  /** Does a style sheet of this page write anything? 'browser' if the browser tells what, a plan if it has to be worked out. */
  function penOf(el) {
    const root = el.getRootNode();
    const rules = rulesOf(root);
    if (!('pen' in rules)) {
      const writes = !rules.whole || rules.some((r) => /:before|:after/.test(r.selector) && /["'(]/.test(r.style.getPropertyValue('content')));
      rules.pen = !writes ? null : getComputedStyle(el, '::before').content === 'normal' ? pencil(rules, root) : 'browser';
    }
    return rules.pen;
  }
  /** How the place before (0) or after (1) the content of an element is styled. */
  function penAt(el, side) {
    const pen = penOf(el);
    const end = side ? 'after' : 'before';
    if (!pen) return null;
    if (pen === 'browser') { const c = getComputedStyle(el, `::${end}`); return { get: (k) => c[k] }; }
    const c = pen.get(el)?.[end];
    return c ? { get: (k) => c[k]?.style.getPropertyValue(k) ?? '', own: (name) => c.content.style.getPropertyValue(name) } : null;
  }

  let drawn = new WeakMap();
  const NOTHING = ['', ''];
  /** What the style sheet writes before (0) or after (1) the content of an element. */
  function drawnAt(el, side) {
    let both = drawn.get(el);
    if (!both) {
      both = NOTHING;
      if (penOf(el)) {
        const told = [0, 1].map((end) => {
          const { get, own } = penAt(el, end) ?? {};
          const content = get?.('content');
          if (!content || content === 'none' || content === 'normal' || content === '""') return '';
          if (get('display') === 'none' || get('visibility') === 'hidden' || get('opacity') === '0') return '';
          const s = wordsOf(content, el, own);
          return !s.trim() || (/^(inline)?$/.test(get('display')) && !/absolute|fixed/.test(get('position')) && !/left|right/.test(get('float'))) ? s : ` ${s} `;
        });
        if (told[0] || told[1]) both = told;
      }
      drawn.set(el, both);
    }
    return both[side];
  }

  /** The children that are really drawn: web components draw their shadow tree, slots draw what was put in. */
  function shown(el) {
    if (el.shadowRoot) return el.shadowRoot.childNodes;
    if (el.localName === 'slot') { const a = el.assignedNodes?.() ?? []; if (a.length) return a; }
    if (el.localName === 'details' && !el.open) return [...el.children].filter((c) => c.localName === 'summary').slice(0, 1);
    if (styleOf(el).folded) return []; // also `hidden="until-found"`
    return el.childNodes;
  }

  /** The text a person reads inside an element, with a space wherever a new block starts. */
  function textIn(el, all = false, budget = { left: 600 }) {
    let s = drawnAt(el, 0);
    for (const c of shown(el)) {
      if (budget.left <= 0) break;
      if (c.nodeType === 3) { s += c.data; budget.left -= c.data.length; continue; }
      if (c.nodeType !== 1) continue;
      const t = c.localName;
      if (SKIP.has(t)) continue;
      if (t === 'br') { s += ' '; continue; }
      if (loose.has(c) || isHidden(c) || isGlyph(c) || (!all && c.getAttribute('aria-hidden') === 'true')) continue;
      const label = c.getAttribute('aria-label');
      if (label) s += ' ' + label + ' ';
      else if (t === 'img') s += ' ' + (c.getAttribute('alt') || '') + ' ';
      else if (t === 'svg') s += ' ' + (c.querySelector('title')?.textContent || '') + ' ';
      else if (t === 'input' || t === 'select' || t === 'textarea') continue;
      else {
        const inner = textIn(c, all, budget);
        s += isBlock(c) ? ' ' + inner + ' ' : apartAs(c, inner);
        if (!inner.trim() && c.title) s += ' ' + c.title + ' ';
      }
    }
    return s + drawnAt(el, 1);
  }

  /** Text about an element that no person sees, but that tells what it is for. */
  function hintsOf(el) {
    const bits = [];
    const take = (e) => {
      for (const a of ['class', 'data-icon', 'data-testid', 'data-test', 'data-test-id', 'data-qa', 'data-action', 'name', 'id', 'title', 'src', 'xlink:href', 'aria-controls']) {
        let v = e.getAttribute?.(a);
        if (!v) continue;
        if (a === 'src') { if (v.startsWith('data:')) continue; v = v.split(/[?#]/)[0].split('/').pop(); }
        if (a === 'xlink:href') v = v.split('#').pop();
        bits.push(v);
      }
      if (e.localName === 'use' && e.getAttribute('href')) bits.push(e.getAttribute('href').split('#').pop());
    };
    take(el);
    if (isGlyph(el) || el.firstElementChild) { const g = isGlyph(el) ? el : el.querySelector('[class*=material-]'); if (g && isGlyph(g)) bits.push(g.textContent.trim().replace(/_/g, '-')); }
    let n = 0;
    for (const e of el.querySelectorAll?.('i,svg,use,img,span,[title]') ?? []) { if (n++ > 6) break; take(e); }
    return bits.join(' ').replace(/([a-z])([A-Z])/g, '$1-$2').toLowerCase().slice(0, 300);
  }
  function meaningOf(hints) {
    for (const [test, word] of ICONS) if (test.test(hints)) return word;
    return '';
  }

  /** Words in code that say nothing about what a thing is for. */
  const IDLE = /^(true|false|null|undefined|none|auto|open|closed|on|off|checked|unchecked|active|inactive|this|event|return|window|document|function|const|let|var|new|btn|button|click|clicked|handle|handler|item|icon|div|span|value|val|key|index|data|toggle|get|set|action|act|cmd|command|name|type|role|test|testid|target|css|style|class)$/;
  const NUMBERED = /(^|-)(id|key|index|idx|uid|ref|cid|pid|sku|time|timestamp)$/;
  const wordsIn = (s) => s.replace(/([a-z])([A-Z])/g, '$1 $2').toLowerCase().split(/[\s_/.,:-]+/).filter((w) => /^[a-z]{3,}$/.test(w) && !IDLE.test(w));
  /** Nobody gave it a name, but its own code may tell what it does: `data-do="save"`, `data-rating="4"`, `onclick="removeRow(3)"`. */
  function codeOf(el) {
    const out = [];
    for (const { name, value } of el.attributes) {
      if (/^on(click|mousedown|mouseup|pointerdown|touchstart)$/.test(name)) out.push(...wordsIn(/[A-Za-z_$][\w$.]*(?=\s*\()/.exec(value)?.[0] ?? ''));
      else if (!name.startsWith('data-') || !value || value.length > 32 || /^data-(state|targets?$|v-|reactid|testid|test|qa|icon|astro|sentry)/.test(name)) continue;
      else if (/^-?\d{1,2}$/.test(value) || /^\d{4}-\d{2}(-\d{2})?$/.test(value)) { if (!NUMBERED.test(name)) out.push(...wordsIn(name.slice(5)), value); }
      else if (/^[a-z][a-z _:.-]+$/i.test(value) && wordsIn(value).length) out.push(...wordsIn(name.slice(5)), ...wordsIn(value));
    }
    return out;
  }

  /**
   * What does a nameless thing look like? '' if people see nothing there that could be pressed:
   * an empty box, a layer over half of the page, a dot too small to hit.
   */
  function looksOf(el) {
    const { width: w, height: h } = el.getBoundingClientRect();
    if (!w || !h) return '';
    const c = getComputedStyle(el);
    // Small browsers know the size of a drawing only from its own attributes.
    const pic = el.localName === 'svg' ? el : el.querySelector('svg,img,i,canvas,picture');
    if (pic || /url\(/.test(`${c.backgroundImage} ${c.maskImage ?? ''}`)) { const high = Math.max(h, Number(pic?.getAttribute('height')) || 0); return high <= 64 ? 'icon' : high <= 400 && w <= 400 ? 'picture' : ''; }
    if (w < 8 || h < 8 || w > 400 || h > 400) return '';
    const round = parseFloat(c.borderRadius) * (/%/.test(c.borderRadius) ? Math.min(w, h) / 100 : 1);
    const seen = (e, s) => !/^(rgba\(.*, 0\)|transparent|)$/.test(s.backgroundColor) || !/^(none|)$/.test(s.backgroundImage) || (parseFloat(s.borderTopWidth) > 0 && !/^(none|hidden|)$/.test(s.borderTopStyle)) || !/^(none|)$/.test(s.boxShadow ?? '');
    if (!seen(el, c) && ![...el.children].slice(0, 4).some((e) => { const r = e.getBoundingClientRect(); return r.width > 3 && r.height > 1 && seen(e, getComputedStyle(e)); })) return '';
    if (h >= 12 && h <= 48 && w >= h * 1.4 && w <= h * 2.6 && round >= h * 0.4) return 'switch';
    return w <= 64 && h <= 64 && round >= Math.min(w, h) * 0.4 ? 'dot' : 'box';
  }

  /** Plain elements cannot say that they are chosen, switched on or out of use. People see it by the color, and the code has a class for it. */
  function paintedState(el) {
    const by = `${el.getAttribute('class') || ''} ${el.getAttribute('data-state') || ''} ${['active', 'selected', 'checked', 'disabled'].filter((k) => el.getAttribute(`data-${k}`) === 'true').join(' ')}`;
    if (/(^|[\s_-])disabled(?=\s|$)/i.test(by)) return 'disabled';
    const [, word] = /(?:^|\s)(?:is-|has-|-{1,2}|js-)?(on|active|selected|sel|checked|chosen|picked|pressed|toggled|current)(?=\s|$)/i.exec(by) ?? [];
    if (word) return /^(on|pressed|toggled)$/i.test(word) ? 'on' : /^(checked|current)$/i.test(word) ? word.toLowerCase() : 'selected';
    // A day or a seat that is only paler than the others. A switch that is "off" is nothing special, a day is.
    const pale = (/(?:^|\s)(?:is-|-{1,2})?(off|taken|occupied|reserved|booked|unavailable|sold-?out|today)(?=\s|$)/i.exec(by)?.[1] || '').toLowerCase();
    return pale === 'off' && /^\s*\d{1,3}\s*$/.test(el.textContent) ? 'marked as off' : pale;
  }

  function roleOf(el) {
    const given = clean(el.getAttribute('role')).split(' ')[0].toLowerCase();
    if (given && given !== 'presentation' && given !== 'none' && given !== 'generic') return given;
    const t = el.localName;
    if (t === 'a' || t === 'area') return el.hasAttribute('href') ? 'link' : !el.name && !el.querySelector('a,button') && clean(el.textContent || el.title || el.getAttribute('aria-label') || drawnAt(el, 0) || drawnAt(el, 1)) ? 'clickable' : '';
    if (t === 'input') { const k = (el.getAttribute('type') || 'text').toLowerCase(); return k === 'hidden' ? 'hidden' : INPUT_ROLE[k] || (el.hasAttribute('list') ? 'combobox' : 'textbox'); }
    if (t === 'select') return el.multiple || el.size > 1 ? 'listbox' : 'combobox';
    if (t === 'header') return el.closest('article,section,aside,nav,main') ? '' : 'banner';
    if (t === 'footer') return el.closest('article,section,aside,nav,main') ? '' : 'contentinfo';
    if (t === 'section') return el.hasAttribute('aria-label') || el.hasAttribute('aria-labelledby') ? 'region' : '';
    if (t === 'form') return 'form';
    if (el.isContentEditable && !el.parentElement?.isContentEditable) return 'textbox';
    return TAG_ROLE[t] || '';
  }

  function byIds(ids) {
    return clean(ids.split(/\s+/).map((id) => { const e = D.getElementById(id); return e ? e.getAttribute('aria-label') || textIn(e, true) : ''; }).join(' '));
  }

  /** The name of an element, as a screen reader would say it. */
  function nameOf(el, role) {
    const by = el.getAttribute('aria-labelledby');
    if (by) { const s = byIds(by); if (s) return s; }
    const label = clean(el.getAttribute('aria-label'));
    if (label) return label;
    const t = el.localName;
    if (t === 'input') {
      const k = (el.getAttribute('type') || '').toLowerCase();
      if (k === 'submit' || k === 'reset' || k === 'button') return clean(el.value) || (k === 'submit' ? 'Submit' : k === 'reset' ? 'Reset' : clean(el.title));
      if (k === 'image') return clean(el.getAttribute('alt') || el.value || el.title);
    }
    if (FIELD.has(role) || role === 'checkbox' || role === 'radio' || role === 'switch') {
      const s = clean([...(el.labels ?? [])].map((l) => textIn(l)).join(' '));
      if (s) return s;
      if (t === 'input' || t === 'select' || t === 'textarea') return clean(el.getAttribute('title') || el.getAttribute('placeholder') || '');
      if (role === 'textbox') return clean(el.getAttribute('title') || el.getAttribute('data-placeholder') || el.getAttribute('aria-placeholder') || '');
    }
    if (t === 'img') return clean(el.getAttribute('alt') ?? el.getAttribute('title') ?? '');
    if (t === 'fieldset') return clean(el.querySelector('legend')?.textContent);
    if (t === 'table') return clean(el.querySelector('caption')?.textContent);
    if (t === 'iframe') return clean(el.getAttribute('title') || el.getAttribute('name'));
    if (BOX.has(role)) return clean(el.getAttribute('title') || '');
    return clean(textIn(el)) || clean(el.getAttribute('title')) || clean(textIn(el, true));
  }

  /** Does the page's own code listen for clicks on this very element? */
  function listens(el) {
    if (el.hasAttribute('onclick') || typeof el.onclick === 'function' || clickers.has(el)) return true;
    for (const k of Object.keys(el)) {
      if (k.startsWith('__reactProps$')) { const p = el[k]; if (p && (p.onClick || p.onMouseDown || p.onPointerDown)) return true; break; }
    }
    if (el._vei && (el._vei.onClick || el._vei.onMousedown)) return true;
    const jq = window.jQuery;
    if (jq?._data) { try { if (jq._data(el, 'events')?.click) return true; } catch { /* not that kind of jQuery */ } }
    return false;
  }

  /** Was this plain element made into something to click? */
  function isClickable(el, parentCursor) {
    if ((styleOf(el).cursor === 'pointer' && parentCursor !== 'pointer') || listens(el)) return true;
    const tab = el.getAttribute('tabindex');
    return tab !== null && Number(tab) >= 0 && el !== D.body;
  }

  /**
   * An open menu often lies inside of the thing that opens it, and hangs out of its box. It is not a part of its name,
   * and what is in it can be pressed by itself.
   */
  function hangingOut(el, link) {
    const b = el.getBoundingClientRect();
    const area = b.width * b.height;
    const out = [];
    for (const c of el.getElementsByTagName('*')) {
      loose.delete(c);
      if (!area || !/^(absolute|fixed)$/.test(styleOf(c).position) || out.some((o) => o.contains(c)) || isHidden(c)) continue;
      const a = c.getBoundingClientRect();
      const [x, y] = [a.x + a.width / 2, a.y + a.height / 2];
      // A small number on the corner of a cart belongs to the cart.
      if (a.width * a.height < area || (x >= b.left && x <= b.right && y >= b.top && y <= b.bottom)) continue;
      // Words that are parked outside of the page are for screen readers, and the text over a picture belongs to the link.
      if (a.right + scrollX <= 0 || a.bottom + scrollY <= 0) continue;
      if (link && !pressable(c).length && !clickers.has(c)) continue;
      loose.add(c);
      out.push(c);
    }
    return out;
  }

  /** A card that can be pressed may hold something plain that does another thing, such as a heart. Its own listener tells, or its own word in the code. */
  function ownPress(el, outer) {
    const own = listens(el) || Object.keys(el.dataset).some((k) => /^(do|act|action|cmd|command|click|event|op|call|method|trigger|handler|toggle|dismiss)$/i.test(k) && el.dataset[k] && outer.dataset?.[k] !== el.dataset[k]);
    if (!own) return false;
    const [a, b] = [el, outer].map((e) => e.getBoundingClientRect());
    return a.width * a.height < b.width * b.height * 0.5 && (!clean(textIn(el)) || clean(textIn(el)) !== clean(textIn(outer)));
  }

  /** Does this box hold a row of short, similar items (a home-made menu, a month of days)? */
  function listInside(el) {
    let box = el;
    // A menu that is shut, or hangs out, is not what the thing itself shows.
    for (let d = 0; d < 4 && box.children.length === 1; d++) { box = box.children[0]; if (isHidden(box) || loose.has(box)) return false; }
    const kids = [...box.children].filter((c) => !isHidden(c) && clean(c.textContent));
    if (kids.length < 2) return false;
    const same = kids.filter((c) => c.localName === kids[0].localName).length;
    return same >= 2 && same >= kids.length * 0.6 && kids.every((c) => clean(c.textContent).length <= 60) && isBlock(kids[0]);
  }

  /** Does an item or a row get pressed itself? Some can take the focus only to be read, so that alone does not count here. */
  const pressedItself = (el, parentCursor) => isClickable(el, parentCursor) && (styleOf(el).cursor === 'pointer' || listens(el));

  /** An empty item that only shows the hand may be the gap between two others. Is there something to see in it, or to know about it? */
  const tells = (el) => listens(el) || nameOf(el, 'clickable') || meaningOf(hintsOf(el)) || looksOf(el);

  /** Is there something else to press in it, or a list of its own? Hidden parts and open menus that hang out do not count. `flow`: and nothing that floats. */
  function holds(el, flow = false) {
    const { cursor } = styleOf(el);
    return [...(el.shadowRoot ?? el).children].some((c) => {
      if (SKIP.has(c.localName) || isHidden(c) || loose.has(c) || (flow && /^(absolute|fixed)$/.test(styleOf(c).position))) return false;
      const role = roleOf(c);
      return CONTROL.has(role) || BOX.has(role) || Boolean(c.control) || isClickable(c, cursor) || (c.localName !== 'svg' && holds(c, flow));
    });
  }

  /** Buttons that only show up while the mouse is over their row: hidden element -> what to point at. */
  function hoverMap() {
    const map = new Map();
    for (const { selector, style } of rulesOf(D)) {
      if (!selector.includes(':hover') || !/display|visibility|opacity/.test(style.cssText)) continue;
      for (const one of apart(selector)) {
        const at = one.indexOf(':hover');
        if (at < 0 || !/[\s>+~]/.test(one.slice(at).trim())) continue;
        const owner = one.slice(0, at).trim();
        try {
          let n = 0;
          for (const el of D.querySelectorAll(one.replace(/:hover/g, ''))) { if (n++ > 200) break; const o = el.closest(owner); if (o && o !== el) map.set(el, o); }
        } catch { /* a selector this browser does not know */ }
      }
    }
    return map;
  }

  /** What can be pressed in a part that is hidden right now. */
  function pressable(el) {
    if (CONTROL.has(roleOf(el))) return [el];
    const real = [...el.querySelectorAll('a[href],button,[role=button],input')];
    if (real.length) return real;
    return isClickable(el, '') ? [el] : [...el.querySelectorAll('*')].filter((e) => isClickable(e, styleOf(e.parentElement).cursor));
  }

  /** The same for the whole page: [what only shows up under the mouse, what the mouse has to be over]. */
  function hoverOnly() {
    fresh();
    const out = [];
    for (const [el, by] of hoverMap()) if (isHidden(el) && !isHidden(by)) for (const e of pressable(el)) out.push([numberOf(e), numberOf(by)]);
    styles = new Map();
    return out;
  }

  // -------------------------------------------------------------------- walking

  /** What is chosen, opened, held down or out of use. */
  function stateOf(el, role) {
    const s = [];
    const aria = (a) => el.getAttribute('aria-' + a);
    if (role === 'checkbox' || role === 'radio' || role === 'switch' || role.startsWith('menuitem')) {
      const c = el.localName === 'input' ? (el.indeterminate ? 'mixed' : String(el.checked)) : aria('checked');
      if (c === 'true') s.push('checked'); else if (c === 'mixed') s.push('mixed'); else if (c !== null && c !== undefined) s.push('not checked');
    }
    if (aria('selected') === 'true' || (role === 'option' && el.selected)) s.push('selected');
    if (aria('expanded') === 'true' || (el.localName === 'summary' && el.parentElement?.open)) s.push('open');
    else if (aria('expanded') === 'false' || el.localName === 'summary') s.push('closed');
    if (aria('pressed') === 'true') s.push('on'); else if (aria('pressed') === 'false') s.push('off');
    if (aria('current') && aria('current') !== 'false') s.push('current');
    if (el.disabled || aria('disabled') === 'true') s.push('disabled');
    if (el.required || aria('required') === 'true') s.push('required');
    if (aria('invalid') === 'true' || (el.validity && !el.validity.valid && el.value)) s.push('invalid');
    if (el.readOnly || aria('readonly') === 'true') s.push('read-only');
    if ((role === 'clickable' || role === 'button') && !s.some((x) => /^(on|off|selected|current|disabled)$/.test(x))) { const by = paintedState(el); if (by) s.push(by); }
    if (D.activeElement === el) s.push('focused');
    return s;
  }

  function valueOf(el, role) {
    if (role === 'password') return el.value ? '•'.repeat(Math.min(8, el.value.length)) : '';
    if (el.localName === 'select') return clean([...el.selectedOptions].map((o) => o.label || o.textContent).join(', '));
    if (el.localName === 'input' && (role === 'checkbox' || role === 'radio' || role === 'button')) return '';
    if (role === 'file') return clean([...(el.files ?? [])].map((f) => f.name).join(', '));
    if ('value' in el && typeof el.value === 'string' && FIELD.has(role)) return clean(el.value);
    if (role === 'textbox' && el.isContentEditable) return clean(el.textContent);
    return clean(el.getAttribute('aria-valuetext') || el.getAttribute('aria-valuenow') || '');
  }

  const sameKind = (el) => el.localName + '.' + [...el.classList].filter((c) => !/\d/.test(c)).sort().slice(0, 2).join('.') + (el.getAttribute('role') || '');

  /** Forget what was known about the looks of the page. */
  const fresh = (signs = false) => { styles = new Map(); sheets = new Map(); drawn = new WeakMap(); glyphs = signs; };

  function index() {
    fresh();
    const nodes = [];
    const hover = hoverMap();
    const vw = innerWidth || 1280;
    const vh = innerHeight || 800;
    let pictures = 0;

    let cell = -1;
    let head = false;
    const spans = new Map();
    // Links cut lines into pieces. What stood between the last piece and the next one of the same line: "", " " or ", ".
    let gap = null;
    let last = null;
    const emit = (node) => {
      if (node.k === 'box') gap = null;
      else {
        if (cell >= 0) { node.c = cell; if (head) node.th = 1; }
        if (gap !== null) node.j = gap;
        gap = '';
        last = node;
      }
      nodes.push(node);
      return nodes.length - 1;
    };
    const place = (node, el, dx, dy) => {
      const r = el.getBoundingClientRect();
      node.b = [Math.round(r.x + dx), Math.round(r.y + dy), Math.round(r.width), Math.round(r.height)];
      node.on = node.b[1] < vh && node.b[1] + node.b[3] > 0 && node.b[0] < vw && node.b[0] + node.b[2] > 0;
    };

    /** Adds one control. `owner` is the element that must be pointed at first, if any. */
    function control(el, role, p, ctx, owner) {
      const node = { k: 'control', i: numberOf(el), p, r: role, n: cut(nameOf(el, role), 160) };
      const h = hintsOf(el);
      let pill = false;
      if (SIGNS[node.n]) node.guess = SIGNS[node.n];
      if (!node.n || /^[^\p{L}\p{N}]+$/u.test(node.n)) {
        const told = node.n || el.href ? [] : codeOf(el);
        const by = h.split(/[\s_/.-]+/).filter((w) => /^[a-z]{3,}$/.test(w) && !/^(has|(in)?active|(un)?selected|(un)?checked|disabled)$/.test(w)).slice(0, 3);
        const g = SIGNS[node.n] || meaningOf(h) || [...told, ...by].filter((w, k, l) => l.indexOf(w) === k || /\d/.test(w)).slice(0, Math.max(3, Math.min(4, told.length))).join(' ');
        // A plain thing that only its own code tells about counts if people can see it.
        const looks = role === 'clickable' && !node.n ? looksOf(el) : '';
        if (g && (role !== 'clickable' || node.n || looks || owner || by.length || meaningOf(h))) node.guess = looks !== 'switch' || /switch|toggle/.test(g) ? g : `${g} switch`;
        else if (looks && !owner) node.guess = looks;
        pill = looks === 'switch';
      }
      if (h) node.x = h;
      const v = valueOf(el, role);
      if (v) node.v = cut(v, 200);
      let s = stateOf(el, role);
      if (pill) s = s.map((x) => (x === 'selected' ? 'on' : x));
      if (s.length) node.s = s;
      if (el.localName === 'select') node.o = [...el.options].slice(0, 60).map((o) => cut(clean(o.label || o.textContent), 60));
      const ph = clean(el.getAttribute('placeholder'));
      if (ph && ph !== node.n) node.ph = cut(ph, 80);
      const d = el.getAttribute('aria-describedby');
      if (d) { const t = byIds(d); if (t) node.d = cut(t, 120); }
      // A link that deletes or changes something with a script (`data-method="delete"`) is a button, and its address is no page.
      if (role === 'link' && !/^(post|put|patch|delete)$/i.test(el.getAttribute('data-method') || el.getAttribute('data-turbo-method') || '')) { try { const u = new URL(el.href, location.href); node.u = u.origin === location.origin ? u.pathname + u.search + u.hash : u.href; node.u = cut(node.u, 200); } catch { /* odd address */ } }
      if (el.hasAttribute('aria-haspopup')) node.pop = el.getAttribute('aria-haspopup') || 'true';
      if (role === 'button' && el.form && /^(submit|image)$/.test(el.type)) node.sub = true;
      if (owner) node.hov = numberOf(owner);
      place(node, el, ctx.dx, ctx.dy);
      return emit(node);
    }

    /** Collects loose text until the next block starts, then writes it down as one node. `alone`: it is all there is in a cell. */
    const flush = (ctx, alone = false) => {
      const t = clean(ctx.buf.s);
      const raw = ctx.buf.s.replaceAll(SEAM, ' ');
      const from = ctx.buf.el;
      ctx.buf.s = '';
      ctx.buf.el = null;
      if (ctx.quiet || !raw) return;
      if (!/[\p{L}\p{N}]/u.test(t) && !(alone && t) && !TELLING.test(t)) { if (gap !== null) gap = `${gap}${raw}`.replace(/\s+/g, ' ').slice(0, 12); return; }
      if (gap !== null && /^\s/.test(raw) && !/\s$/.test(gap)) gap += ' ';
      const node = { k: 'text', p: ctx.p, t };
      if (from) {
        // The element is remembered, so that text can be clicked by quoting it.
        node.i = numberOf(from, true);
        const c = t.length < 80 ? clean(`${from.getAttribute('class') || ''} ${from.id} ${from.parentElement?.getAttribute('class') || ''}`).toLowerCase().slice(0, 80) : '';
        if (c) node.x = c;
        node.y = Math.round(from.getBoundingClientRect().y + ctx.dy);
      }
      emit(node);
      if (/\s$/.test(raw)) gap = ' ';
    };
    /** Writes down what is left of the line. After that a new one starts. */
    const endLine = (ctx, alone) => { flush(ctx, alone); if (gap?.trim() && last) last.e = gap.trimEnd(); gap = null; };

    function walk(el, ctx) {
      const tag = el.localName;
      if (SKIP.has(tag)) return;
      const st = styleOf(el);
      if (st.display === 'none' || st.visibility === 'hidden' || st.opacity === '0') {
        const owner = hover.get(el);
        if (owner && !isHidden(owner)) {
          for (const c of pressable(el)) {
            flush(ctx);
            const before = gap;
            const n = nodes[control(c, CONTROL.has(roleOf(c)) ? roleOf(c) : 'clickable', ctx.p, ctx, owner)];
            if (n.r === 'clickable' && !n.n && !n.guess) { nodes.pop(); gap = before; }
          }
          return;
        }
        if (st.display === 'none') return;
      }
      const vis = st.visibility !== 'hidden' && st.visibility !== 'collapse';
      let role = roleOf(el);
      if (role === 'hidden') return;
      const ariaHidden = el.getAttribute('aria-hidden') === 'true';

      // A label that stands in for a checkbox people cannot see.
      if (tag === 'label') {
        const c = el.control;
        if (c) {
          const cr = roleOf(c);
          const gone = isHidden(c) || styleOf(c).opacity === '0' || c.getBoundingClientRect().width < 2;
          if (gone && (cr === 'checkbox' || cr === 'radio' || cr === 'file')) {
            flush(ctx);
            const at = control(el, cr, ctx.p, ctx);
            nodes[at].n = cut(nameOf(c, cr) || clean(textIn(el)), 160);
            nodes[at].s = stateOf(c, cr);
            ctx.done.add(c);
          }
          const inner = { ...ctx, quiet: true, buf: { s: '' } };
          for (const k of el.children) walk(k, inner);
          return;
        }
      }
      if (ctx.done.has(el)) return;
      if (loose.has(el)) ctx = { ...(ctx.around || ctx), cursor: ctx.cursor, items: listInside(el) };

      const plain = !role || (!CONTROL.has(role) && !BOX.has(role) && role !== 'heading');
      if (vis && plain && ctx.card && !ariaHidden && tag !== 'svg' && !(el instanceof SVGElement) && ownPress(el, ctx.card)) role = 'clickable';
      if (vis && plain && !ctx.quiet && !ariaHidden && tag !== 'body' && tag !== 'html' && tag !== 'svg' && !(el instanceof SVGElement) && isClickable(el, ctx.cursor)) {
        const menus = el.children.length ? hangingOut(el) : [];
        // Something that opens a menu has a face of its own. Without one it is only the box around the menu.
        const faceless = menus.length > 0 && !clean(textIn(el)) && ![...el.querySelectorAll('svg,img,i')].some((e) => !menus.some((m) => m.contains(e)) && !isHidden(e) && e.getBoundingClientRect().width >= 4);
        // Skip big wrappers that listen for every click (frameworks do that) and wrappers around one real control.
        const inner = [...el.querySelectorAll('a[href],button,input,select,textarea,[role=button],[role=link],[role=checkbox],[role=tab],[role=option]')].filter((e) => !menus.some((m) => m.contains(e)));
        const r = inner.length ? el.getBoundingClientRect() : null;
        const wrapper = faceless || inner.some((e) => FIELD.has(roleOf(e))) || (inner.length === 1 && clean(textIn(inner[0])) === clean(textIn(el)))
          || (r && (el.parentElement === D.body || r.width * r.height > vw * vh * 0.4)) || inner.length > 8;
        const list = !inner.length && listInside(el);
        if (list) ctx = { ...ctx, items: true };
        else if (!wrapper && menus.reduce((n, m) => n - m.getElementsByTagName('*').length, el.getElementsByTagName('*').length) < 60) role = 'clickable';
      } else if (vis && plain && ctx.items && !ctx.quiet && !ariaHidden && tag !== 'text' && !listInside(el)) {
        // The box around this one listens for clicks on its items.
        const t = clean(textIn(el));
        const twins = el.parentElement ? [...el.parentElement.children].filter((c) => c.localName === tag).length : 0;
        if (t && t.length <= 60 && twins >= 2) role = 'clickable';
      } else if (vis && role === 'list' && !ctx.quiet && !ariaHidden && (ctx.items || (pressedItself(el, ctx.cursor) && listInside(el)))) {
        // It hears the clicks on its items, unless there are other controls in them.
        ctx = { ...ctx, items: ![...el.children].some((c) => holds(c)) };
      } else if (vis && (role === 'listitem' || role === 'article') && !ariaHidden) {
        // In home-made menus the <li> itself gets pressed. It stays an item of its list, and the control stands in it.
        const own = ctx.card ? ownPress(el, ctx.card) : !ctx.quiet && pressedItself(el, ctx.cursor);
        if ((own || (ctx.items && !ctx.quiet && role === 'listitem')) && !holds(el, true)) {
          hangingOut(el);
          const t = clean(textIn(el));
          if ((t || (own && tells(el))) && t.length <= 60 && !holds(el)) {
            endLine(ctx);
            ctx = { ...ctx, p: emit({ k: 'box', p: ctx.p, r: role === 'listitem' ? 'item' : role }), buf: { s: '' } };
            role = 'clickable';
          }
        }
      }

      if (vis && CONTROL.has(role) && !(role === 'gridcell' && !isClickable(el, ctx.cursor) && (el.querySelector('a[href],button,input') || clean(el.textContent).length > 24)) && !(role === 'listbox' && tag !== 'select')) {
        const own = isBlock(el);
        if (own) endLine(ctx); else flush(ctx);
        const before = gap;
        if (role !== 'clickable' && el.children.length && tag !== 'select') hangingOut(el, role === 'link');
        const at = control(el, role, ctx.p, ctx);
        if (role === 'clickable' && !nodes[at].n && !nodes[at].guess) { nodes.pop(); gap = before; } else {
          // Real pages do nest controls inside controls. Keep the inner ones, but do not repeat the text.
          const inner = { ...ctx, p: at, quiet: true, buf: { s: '' }, cursor: 'pointer', around: ctx, card: role === 'clickable' || role === 'link' || role === 'button' ? el : null };
          if (tag !== 'select') for (const k of (el.shadowRoot ?? el).children) walk(k, inner);
          gap = own ? null : '';
          return;
        }
      }

      if (role === 'heading') {
        endLine(ctx);
        const at = emit({ k: 'heading', p: ctx.p, i: numberOf(el, true), y: Math.round(el.getBoundingClientRect().y + ctx.dy), l: Number(el.getAttribute('aria-level')) || Number(tag[1]) || 2, n: cut(nameOf(el, role), 200) });
        // Some sites put whole menus inside a heading. Those keep their own texts.
        const inner = { ...ctx, p: at, quiet: [...el.children].filter(isBlock).length < 2, buf: { s: '' } };
        gap = null;
        for (const k of el.children) walk(k, inner);
        gap = null;
        return;
      }

      if (tag === 'img' || role === 'img') {
        const alt = nameOf(el, 'img');
        if (vis && alt && !ctx.quiet && alt.length > 2 && !ariaHidden) { flush(ctx); emit({ k: 'text', p: ctx.p, i: numberOf(el, true), t: 'image: ' + cut(alt, 120), y: Math.round(el.getBoundingClientRect().y + ctx.dy) }); }
        return;
      }
      if (role === 'canvas' || role === 'video') { if (vis && !ctx.quiet) { flush(ctx); pictures++; emit({ k: 'text', p: ctx.p, t: `[${role}: only a picture, its content cannot be read as text]` }); } return; }
      if (tag === 'svg' || el instanceof SVGElement) {
        // Sometimes the picture itself is the button.
        if (vis && !ctx.quiet && tag === 'svg' && isClickable(el, ctx.cursor) && !el.querySelector('text,a,[role=button]')) {
          flush(ctx);
          const before = gap;
          const n = nodes[control(el, 'clickable', ctx.p, ctx)];
          if (n.n || n.guess) return;
          nodes.pop();
          gap = before;
        }
        if (vis && !ctx.quiet) { const t = clean([...el.querySelectorAll('text')].map((x) => x.textContent).join(' ')); if (t) { flush(ctx); emit({ k: 'text', p: ctx.p, t: 'image text: ' + cut(t, 200) }); } }
        for (const k of el.children) if (clickers.has(k) || k.hasAttribute('onclick') || k.getAttribute('role') === 'button') { flush(ctx); control(k, 'clickable', ctx.p, ctx); }
        return;
      }
      if (tag === 'iframe') {
        let doc = null;
        try { doc = el.contentDocument; } catch { /* another site */ }
        flush(ctx);
        if (doc?.body?.childNodes.length) {
          const r = el.getBoundingClientRect();
          const at = emit({ k: 'box', p: ctx.p, r: 'frame', n: nameOf(el, 'iframe') });
          walk(doc.body, { ...ctx, p: at, dx: ctx.dx + r.x, dy: ctx.dy + r.y, buf: { s: '' } });
        }
        return;
      }
      if (tag === 'br') { ctx.buf.s += ' '; return; }
      if (plain && isGlyph(el)) return;

      let next = ctx;
      let popup = -1;
      let items = null;
      let asBox = BOX.has(role);
      const kids = shown(el);
      if (!asBox && el.children.length >= 3 && !ctx.quiet) {
        // Cards and rows made of plain divs: three or more children of the same kind.
        const count = new Map();
        for (const c of el.children) { const k = sameKind(c); count.set(k, (count.get(k) || 0) + 1); }
        const [kind, n] = [...count].sort((a, b) => b[1] - a[1])[0];
        const first = [...el.children].find((c) => sameKind(c) === kind);
        if (n >= 3 && n >= el.children.length * 0.6 && isBlock(first) && !/^(br|p|h\d|script|style|option|svg|path)$/.test(first.localName)) { items = kind; asBox = true; role = 'list'; }
      }
      const block = asBox || isBlock(el);
      if (block) endLine(ctx);
      if (asBox && vis) {
        const node = { k: 'box', p: ctx.p, r: role === 'listitem' || role === 'row' ? 'item' : role === 'table' || role === 'grid' || role === 'treegrid' ? 'table' : role };
        const n = role === 'form' || role === 'list' || role === 'listitem' || role === 'row' ? clean(el.getAttribute('aria-label') || '') : cut(nameOf(el, role), 100);
        if (n) node.n = n;
        if (role === 'dialog' || role === 'alertdialog') node.top = true;
        next = { ...ctx, p: emit(node), buf: { s: '' } };
      } else if (block && vis && (st.position === 'fixed' || st.position === 'absolute') && Number(st.z) >= 100 && el.children.length && !ctx.top && !/^(header|nav|main|footer)$/.test(tag) && !el.querySelector('nav,[role=navigation],main,h1')) {
        // Something floats above the page. A bar with the menu of the site is no popup.
        popup = emit({ k: 'box', p: ctx.p, r: 'popup', top: true });
        next = { ...ctx, p: popup, buf: { s: '' }, top: true };
      }
      next = { ...next, cursor: st.cursor };
      if (!block) next.buf = ctx.buf;
      // Cells know their column, also when others reach over several rows or columns.
      const table = tag === 'tr' ? el.closest('table') || el.parentElement : null;
      const taken = table && (spans.get(table) || []);
      if (table) spans.set(table, taken);
      // A row that gets pressed itself: its first text stands for it, and all cells stay as they are. A link in it does the same already.
      const title = table && vis && !ctx.quiet && !ariaHidden && pressedItself(el, ctx.cursor) && !el.querySelector('a,tr')
        && [...el.children].find((c) => { const t = c.localName === 'td' && !holds(c) && clean(textIn(c)); return t && t.length <= 60; });
      const free = (at) => { while (taken[at] > 0) taken[at++]--; return at; };
      let column = 0;
      const had = nodes.length;
      const write = (side) => { const t = vis && !ariaHidden ? drawnAt(el, side) : ''; if (t) { if (!next.buf.el && t.trim()) next.buf.el = el; next.buf.s += t; } };
      const seam = !block && vis && !ariaHidden && /^inline-/.test(st.display) && clean(el.textContent).length > 1;
      if (seam && next.buf.s) next.buf.s += SEAM;
      write(0);
      for (const c of kids) {
        if (c.nodeType === 3) { if (vis && !ariaHidden) { if (!next.buf.el && c.data.trim()) next.buf.el = el; next.buf.s += c.data; } continue; }
        if (c.nodeType !== 1) continue;
        if (items && sameKind(c) === items && !isHidden(c)) {
          endLine(next);
          const it = { ...next, p: emit({ k: 'box', p: next.p, r: 'item' }), buf: { s: '' } };
          walk(c, it);
          endLine(it);
        } else if (table && (c.localName === 'td' || c.localName === 'th')) {
          const was = [cell, head];
          [cell, head] = [column = free(column), c.localName === 'th'];
          walk(c, c === title ? { ...next, items: true } : next);
          [cell, head] = was;
          for (let n = Math.min(99, Number(c.getAttribute('colspan')) || 1); n > 0; n--) taken[column++] = (Number(c.getAttribute('rowspan')) || 1) - 1;
        } else walk(c, next);
      }
      write(1);
      if (seam && next.buf.s) next.buf.s += SEAM;
      if (table) while (column < taken.length) column = Math.max(column + 1, free(column));
      const alone = nodes.length === had && (tag === 'td' || tag === 'th' || role === 'cell');
      if (alone && vis && !ctx.quiet && !clean(next.buf.s)) {
        // Tables that compare things often show a picture of a tick or a cross and nothing else.
        const pic = el.querySelector('svg,img,i,[class*=icon]');
        const g = pic && !isHidden(pic) && meaningOf(hintsOf(pic));
        if (g) emit({ k: 'text', p: next.p, i: numberOf(el, true), t: `image: ${g === 'close' ? 'cross' : g}`, y: Math.round(el.getBoundingClientRect().y + ctx.dy) });
      }
      if (block || tag === 'td' || tag === 'th') endLine(next, alone);
      // A single button that floats somewhere is just a button.
      if (popup >= 0) { const inside = nodes.slice(popup + 1); if (inside.filter((n) => n.k === 'control').length < 2 && !inside.some((n) => n.k === 'text' || n.k === 'heading')) nodes[popup] = { k: 'box', p: ctx.p, r: 'group' }; }
    }

    const root = D.body || D.documentElement;
    const ctx = { p: -1, buf: { s: '' }, dx: 0, dy: 0, quiet: false, cursor: 'auto', done: new Set(), top: false };
    if (root) { walk(root, ctx); flush(ctx); }
    styles = new Map();
    return { url: location.href, title: clean(D.title), ready: D.readyState, nodes, pictures, elements: D.getElementsByTagName('*').length };
  }

  // --------------------------------------------------------------------- acting

  /** A place where the mouse does nothing: the empty page, or else the biggest thing that is not part of `menu`. */
  function aside(menu) {
    let best = [0, 0];
    let size = -1;
    for (let k = 0; k < 63; k++) {
      const [x, y] = [((k % 9) + 0.5) * (innerWidth / 9), (Math.floor(k / 9) + 0.5) * (innerHeight / 7)];
      const e = D.elementFromPoint?.(x, y);
      if (e && menu.contains(e)) continue;
      if (!e || e === D.body || e === D.documentElement) return [x, y];
      const r = e.getBoundingClientRect();
      if (r.width * r.height > size) { size = r.width * r.height; best = [x, y]; }
    }
    return best;
  }

  /**
   * Where to click: in the middle, or on another part when something covers the middle. Says so when all of it is
   * covered. If that is a menu which is only open because the mouse is on it, `aside` is where the mouse can go.
   */
  function point(n) {
    const el = elementOf(n);
    if (!el) return { gone: true };
    const off = el.disabled || el.getAttribute('aria-disabled') === 'true';
    el.scrollIntoView?.({ block: 'center', inline: 'center' });
    const r = el.getBoundingClientRect();
    const under = (x, y) => el.ownerDocument.elementFromPoint?.(x, y);
    const mine = (e) => Boolean(e) && (el.contains(e) || (el.localName === 'label' && el.control === e) || (e.localName === 'label' && e.control === el));
    let dx = 0;
    let dy = 0;
    for (let w = el.ownerDocument.defaultView; w && w !== window; w = w.parent) { const f = w.frameElement?.getBoundingClientRect(); if (f) { dx += f.x; dy += f.y; } }
    let x = r.x + r.width / 2;
    let y = r.y + r.height / 2;
    const hit = under(x, y);
    let covered = '';
    let menu = null;
    if (r.width < 1 || r.height < 1) covered = 'nothing to click, it has no size';
    else if (hit && !mine(hit)) {
      const free = [...el.getClientRects()].slice(0, 4).flatMap((q) => SPOTS.map(([a, b]) => [q.x + q.width * a, q.y + q.height * b])).find(([a, b]) => mine(under(a, b)));
      if (free) [x, y] = free;
      else if (!hit.contains(el)) {
        covered = cut(clean(hit.getAttribute('aria-label') || textIn(hit) || hit.id || hit.localName), 60) || hit.localName;
        for (let e = hit; e && !e.contains(el); e = e.parentElement) if (e.matches(':hover')) menu = e;
      }
    }
    return { x: x + dx, y: y + dy, covered, ...(menu && { aside: aside(menu) }), ...(off && { disabled: true }) };
  }
  const SPOTS = [[0.5, 0.5], [0.1, 0.5], [0.9, 0.5], [0.5, 0.1], [0.5, 0.9], [0.1, 0.1], [0.9, 0.9], [0.1, 0.9], [0.9, 0.1], [0.3, 0.3], [0.7, 0.7], [0.3, 0.7], [0.7, 0.3]];

  /** Is the mouse over this element? */
  const pointed = (n) => { const el = elementOf(n); return !el || el.matches(':hover'); };
  /** What the page hears when the mouse comes, for the rare case that the mouse cannot get there. */
  function float(n) {
    const el = elementOf(n);
    for (const t of ['pointerover', 'mouseover', 'pointerenter', 'mouseenter', 'pointermove', 'mousemove']) el?.dispatchEvent(new (t.startsWith('pointer') && window.PointerEvent ? PointerEvent : MouseEvent)(t, { bubbles: !t.endsWith('enter'), cancelable: true, composed: true, view: window }));
  }

  /**
   * A click made by script, with every event a real click would send. `twice`: a double click.
   * `inner`: on the innermost part in its middle, as with a mouse. A script gets no further than to the outside of a locked part.
   */
  function poke(n, twice, inner) {
    const el = elementOf(n);
    aim = null;
    begin();
    if (!el) return false;
    let at = el;
    if (inner) {
      const r = el.getBoundingClientRect();
      at = el.ownerDocument.elementFromPoint?.(r.x + r.width / 2, r.y + r.height / 2);
      if (!at || !el.contains(at)) at = el;
      while (at !== el && !at.click) at = at.parentElement;
    }
    const o = { bubbles: true, cancelable: true, composed: true, view: window, button: 0 };
    const tell = (...types) => { for (const t of types) at.dispatchEvent(new (t.startsWith('pointer') && window.PointerEvent ? PointerEvent : MouseEvent)(t, o)); };
    for (let k = 0; k < (twice ? 2 : 1); k++) {
      tell('pointerover', 'mouseover', 'pointerdown', 'mousedown');
      el.focus?.();
      tell('pointerup', 'mouseup');
      // The parts of a picture have no `click()`.
      if (at.click) at.click(); else tell('click');
    }
    if (twice) tell('dblclick');
    return true;
  }

  function focus(n, empty) {
    const el = elementOf(n);
    if (!el) return false;
    el.focus?.();
    if (empty) { if (typeof el.select === 'function') el.select(); else if (el.isContentEditable) { const s = getSelection(); s.selectAllChildren(el); } }
    return D.activeElement === el;
  }

  /** Gets ready for an action: forgets old timers and remembers what is aimed at. */
  function mark(n) {
    begin();
    due.clear();
    const el = n ? elementOf(n) : null;
    aim = el && { el, hit: null };
    if (el) guard(el.ownerDocument.defaultView);
  }

  /** The field that has the focus now, if it can be typed into. */
  /** What has the focus, also inside of web components and frames. */
  function focused() {
    let e = D.activeElement;
    for (;;) {
      let next = e?.shadowRoot?.activeElement;
      try { next ||= e?.contentDocument?.activeElement; } catch { /* another site */ }
      if (!next) return e;
      e = next;
    }
  }
  function active() {
    const e = focused();
    return e && e.localName !== 'body' && FIELD.has(roleOf(e)) ? numberOf(e) : 0;
  }

  const named = (b) => (b ? nameOf(b, 'button') || valueOf(b, 'button') || meaningOf(hintsOf(b)) : '');
  /** What would Enter press here? The button of the form. A chat box has none, but a "Send" button next to it. */
  function submitName(n) {
    const el = elementOf(n);
    if (!el) return '';
    const main = el.form && [...el.form.querySelectorAll('button,input[type=image]'), ...el.form.elements].find((e) => (e.localName === 'button' && e.type === 'submit') || (e.localName === 'input' && /^(submit|image)$/.test(e.type)));
    if (main) return named(main);
    // Enter in a field that searches or filters sends nothing.
    if (/search|filter|find|such|busc|cherch/i.test(`${el.type} ${nameOf(el, roleOf(el))} ${el.getAttribute('placeholder')}`)) return '';
    for (let e = el.form || el.parentElement, d = 0; e && e !== D.body && d < 5; e = e.parentElement, d++) {
      const near = [...e.querySelectorAll('button,[role=button],input[type=button],input[type=submit]')].filter((b) => b.getBoundingClientRect().width > 0);
      if (near.length) return near.length > 8 ? '' : near.map(named).find((s) => s && (refuse?.test(s) || /^\W*(send|post|reply|publish|submit|pay|buy|order)\b/i.test(s))) ?? '';
    }
    return '';
  }
  /** Where does this link lead? Nowhere if it acts by itself: it has a script of its own, or it stays on the page, but not for a mark that is there (`#delete`). */
  function goes(n) {
    const a = elementOf(n)?.closest('a[href],area[href]');
    if (!a || a.hasAttribute('onclick') || /^(post|put|patch|delete)$/i.test(a.getAttribute('data-method') || a.getAttribute('data-turbo-method') || '')) return '';
    const doc = a.ownerDocument;
    const u = new URL(a.getAttribute('href'), a.baseURI || doc.URL);
    // `#/orders` and `#!orders` are pages of their own in some apps.
    if (/^#[/!]/.test(u.hash) || u.href.split('#')[0] !== doc.URL.split('#')[0]) return u.href;
    let mark = u.hash.slice(1);
    try { mark = decodeURIComponent(mark); } catch { /* then it is written as it is */ }
    return mark && !listens(a) && (doc.getElementById(mark) || doc.getElementsByName(mark).length) ? u.href : '';
  }
  /** What would this key press right now? */
  function pressing(key) {
    const el = focused();
    const k = String(key).split('+').pop().trim().toLowerCase();
    if (!el || el === D.body) return '';
    const button = /^(button|link|clickable|menuitem)$/.test(roleOf(el));
    if (/^(enter|return|numpadenter)$/.test(k)) return button ? named(el) : submitName(numberOf(el));
    if (/^(space|)$/.test(k)) return button ? named(el) : '';
    return k === 'delete' && !FIELD.has(roleOf(el)) && !el.isContentEditable ? 'Delete' : '';
  }

  /** Drag and drop the way HTML5 pages expect it. Real mouse moves alone do not start it. */
  function carry(a, b) {
    const from = elementOf(a);
    const to = elementOf(b);
    if (!from || !to) return false;
    const data = typeof DataTransfer === 'function' ? new DataTransfer() : { data: {}, setData(k, v) { this.data[k] = v; }, getData(k) { return this.data[k] ?? ''; }, types: [], files: [], items: [] };
    const send = (el, type) => {
      const r = el.getBoundingClientRect();
      const o = { bubbles: true, cancelable: true, composed: true, clientX: r.x + r.width / 2, clientY: r.y + r.height / 2 };
      const e = typeof DragEvent === 'function' ? new DragEvent(type, { ...o, dataTransfer: data }) : new MouseEvent(type, o);
      if (!e.dataTransfer) Object.defineProperty(e, 'dataTransfer', { value: data });
      return el.dispatchEvent(e);
    };
    begin();
    send(from, 'dragstart'); send(to, 'dragenter');
    const taken = !send(to, 'dragover');
    send(to, 'drop'); send(from, 'dragend');
    return taken;
  }

  /** Sets a field the way frameworks notice: through the built-in setter, then input and change. */
  function setValue(n, text) {
    const el = elementOf(n);
    if (!el) return null;
    if (el.isContentEditable) el.textContent = text;
    else {
      const proto = el.localName === 'textarea' ? HTMLTextAreaElement.prototype : el.localName === 'select' ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
      const set = Object.getOwnPropertyDescriptor(proto, 'value')?.set;
      if (set) set.call(el, text); else el.value = text;
    }
    begin();
    el.dispatchEvent(new Event('input', { bubbles: true, composed: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
    return read(n);
  }

  function read(n) {
    const el = elementOf(n);
    if (!el) return null;
    const target = el.localName === 'label' && el.control ? el.control : el;
    const role = roleOf(target);
    return { role, value: target.isContentEditable ? clean(target.textContent) : typeof target.value === 'string' ? target.value : '', checked: target.checked ?? null,
      state: stateOf(target, role), type: target.getAttribute('type') || '', tag: target.localName, name: nameOf(target, role) };
  }

  /** Picks an option by its text, its value, or the closest match. */
  function choose(n, want) {
    const el = elementOf(n);
    if (!el || el.localName !== 'select') return { error: 'not a list' };
    const low = (s) => clean(s).toLowerCase();
    const bare = (s) => low(s).replace(/[^\p{L}\p{N}]+/gu, ' ').trim().split(' ').map((x) => (x.length > 3 ? x.replace(/s$/, '') : x));
    const w = low(want);
    const words = bare(want);
    const all = [...el.options];
    const label = (o) => low(o.label || o.textContent);
    const has = all.filter((o) => { const l = bare(label(o)); return words.every((x) => l.includes(x)); }).sort((a, b) => label(a).length - label(b).length);
    const hit = all.find((o) => label(o) === w) || all.find((o) => low(o.value) === w) || all.find((o) => bare(label(o)).join(' ') === words.join(' ')) || has[0] || all.find((o) => label(o).startsWith(w)) || all.find((o) => label(o).includes(w));
    if (!hit) return { error: `no option "${want}"`, options: all.slice(0, 40).map((o) => clean(o.label || o.textContent)) };
    hit.selected = true;
    begin();
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
    return { value: clean(hit.label || hit.textContent) };
  }

  /** The shortest way to an element that leads to this one and no other. ` >>> ` goes into a web component or a frame. */
  function pathTo(el) {
    const root = el.getRootNode();
    const path = [];
    const hit = (css) => { try { return root.querySelector(css) === el; } catch { return false; } };
    for (let e = el; e; e = e.parentElement) {
      if (e === root.body) { if (!hit(path.join(' > '))) path.unshift('body'); break; }
      if (path.length >= 6 && hit(path.join(' > '))) break;
      const id = e.id && !/\d{3,}/.test(e.id) ? `${e.localName === 'iframe' ? 'iframe' : ''}#${CSS.escape(e.id)}` : '';
      if (id && root.querySelector(id) === e) { path.unshift(id); break; }
      const same = e.parentElement ? [...e.parentElement.children].filter((c) => c.localName === e.localName) : [e];
      path.unshift(e.localName + (same.length > 1 ? `:nth-of-type(${same.indexOf(e) + 1})` : ''));
    }
    const around = root.host || (root !== D && root.defaultView?.frameElement);
    return `${around ? `${pathTo(around)} >>> ` : ''}${path.join(' > ')}`;
  }

  /** Facts that let the same element be found again on another day. */
  function fingerprint(n) {
    const el = elementOf(n);
    if (!el) return null;
    let role = roleOf(el) || 'clickable';
    // An <li> that gets pressed itself. Texts count from a million on, so its number tells.
    if (BOX.has(role) && !CONTROL.has(role) && n < 1e6) role = 'clickable';
    const item = el.closest('li,tr,article,[role=listitem],[role=row]');
    let head = null;
    for (let e = el; e && !head; e = e.parentElement) { let s = e.previousElementSibling; while (s && !head) { head = /^h[1-6]$/.test(s.localName) ? s : s.querySelector?.('h1,h2,h3,h4,h5,h6'); s = s.previousElementSibling; } }
    return { role, name: cut(nameOf(el, role), 160), css: pathTo(el), hints: hintsOf(el).slice(0, 120), row: item && item !== el ? cut(clean(textIn(item)), 120) : '', section: head ? cut(clean(textIn(head)), 80) : '' };
  }

  function locate(css) {
    try {
      const e = css.split(' >>> ').reduce((at, part) => (at === D ? D : at.shadowRoot || at.contentDocument).querySelector(part), D);
      return e ? numberOf(e) : 0;
    } catch { return 0; }
  }

  /** The full text of one element, or of the whole page. */
  function read_text(n, max = 20000) {
    const el = n ? elementOf(n) : D.querySelector('main,[role=main],article') || D.body;
    return el ? clean(el.innerText ?? el.textContent).slice(0, max) : '';
  }

  /** Two fields of one form, and not its button. */
  function mates(i, j) {
    const [a, b] = [elementOf(i), elementOf(j)];
    return Boolean(a && b && a !== b && a.form && a.form === b.form && !b.matches('button,[type=submit],[type=image],[type=button],[type=reset]'));
  }

  const api = { mates, index, point, poke, pointed, float, focus, setValue, read, choose, fingerprint, locate, text: read_text, elementOf, number: (el) => numberOf(el), listens, hoverOnly, tools: { numberOf, clean, cut, textIn, nameOf, valueOf, stateOf, roleOf, listInside, fresh, penOf, penAt, draws, CONTROL }, drawn: (el) => [drawnAt(el, 0), drawnAt(el, 1)], mark, active, submitName, goes, pressing, carry, landed: () => !aim || aim.hit === true,
    calm: () => ({ idle: performance.now() - lastChange, ready: D.readyState, due: dueIn() }),
    said: () => said.splice(0), answers: (yes, no = '') => { answerYes = yes; refuse = no ? new RegExp(no, 'i') : null; }, startAt: (n, t) => { nextNumber = Math.max(nextNumber, n); nextText = Math.max(nextText, t); }, last: () => [nextNumber, nextText] };
  Object.defineProperty(window, '__pacenote', { value: api, enumerable: false });
}
