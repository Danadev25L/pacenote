/**
 * What an ordinary AI agent sees of a page.
 *
 * Most agents of today get a page as the list that Playwright and its MCP server print. This function gives the
 * same list, line by line, and says which element each line stands for. It follows the rules of the page snapshot
 * in playwright-core 1.66 (https://playwright.dev, Apache-2.0), but it is written anew, because it also has to work
 * in small browsers, which do not know the size of everything and do not tell what a style sheet writes.
 *
 * Two things are different on purpose: passwords are only shown as dots, and frames from other sites stay closed.
 *
 * It runs INSIDE the page, after pageScript, so it may not use anything from outside itself.
 */
function plainScript() {
  const P = window.__pacenote;
  if (!P || P.plain) return;
  const D = document;
  const { numberOf, clean, cut, textIn, valueOf, roleOf, listInside, fresh, penOf, penAt, draws, CONTROL } = P.tools;

  const set = (s) => new Set(s.split(' '));
  const ROLES = set('alert alertdialog application article banner blockquote button caption cell checkbox code columnheader combobox complementary contentinfo definition deletion dialog directory document emphasis feed figure form generic grid gridcell group heading img insertion link list listbox listitem log main mark marquee math meter menu menubar menuitem menuitemcheckbox menuitemradio navigation none note option paragraph presentation progressbar radio radiogroup region row rowgroup rowheader scrollbar search searchbox separator slider spinbutton status strong subscript superscript switch tab table tablist tabpanel term textbox time timer toolbar tooltip tree treegrid treeitem');
  const TAGS = {
    article: 'article', aside: 'complementary', blockquote: 'blockquote', button: 'button', caption: 'caption', code: 'code', datalist: 'listbox', dd: 'definition',
    del: 'deletion', details: 'group', dfn: 'term', dt: 'term', dialog: 'dialog', em: 'emphasis', fieldset: 'group', figure: 'figure', h1: 'heading', h2: 'heading',
    h3: 'heading', h4: 'heading', h5: 'heading', h6: 'heading', hr: 'separator', html: 'document', ins: 'insertion', li: 'listitem', main: 'main', mark: 'mark',
    math: 'math', menu: 'list', meter: 'meter', nav: 'navigation', ol: 'list', optgroup: 'group', option: 'option', output: 'status', p: 'paragraph', progress: 'progressbar',
    search: 'search', strong: 'strong', sub: 'subscript', sup: 'superscript', svg: 'img', table: 'table', tbody: 'rowgroup', textarea: 'textbox', tfoot: 'rowgroup',
    thead: 'rowgroup', time: 'time', tr: 'row', ul: 'list',
  };
  /** Names of these come from what is in them. */
  const BY_CONTENT = set('button cell checkbox columnheader gridcell heading link menuitem menuitemcheckbox menuitemradio option radio row rowheader switch tab tooltip treeitem');
  /** What is in these belongs to the name of what is around them. */
  const PASS_ON = new Set(['', ...set('caption code contentinfo definition deletion emphasis insertion list listitem mark none paragraph presentation region row rowgroup section strong subscript superscript table term time')]);
  const NAMELESS = set('caption code definition deletion emphasis generic insertion mark paragraph presentation strong subscript suggestion superscript term time');
  /** Names of these are kept, even if everything in the name is also told below. */
  const TITLED = set('alertdialog dialog banner complementary contentinfo form main navigation region search application document figure group grid listbox menu menubar radiogroup tablist tabpanel toolbar tree treegrid table columnheader rowheader');
  const CAN = {
    checked: set('checkbox menuitemcheckbox option radio switch menuitemradio treeitem'),
    disabled: set('application button gridcell group link menuitem scrollbar separator tab checkbox columnheader combobox grid listbox menu menubar menuitemcheckbox menuitemradio option radio radiogroup row rowheader searchbox slider spinbutton switch tablist textbox toolbar tree treegrid treeitem'),
    expanded: set('application button checkbox combobox gridcell link listbox menuitem row rowheader tab treeitem columnheader menuitemcheckbox menuitemradio switch'),
    invalid: set('application checkbox columnheader combobox gridcell listbox radiogroup rowheader searchbox slider spinbutton switch textbox tree'),
    level: set('heading listitem row treeitem'),
    required: set('checkbox combobox gridcell listbox radiogroup spinbutton textbox tree columnheader rowheader searchbox switch treegrid'),
    selected: set('gridcell option row tab rowheader columnheader treeitem'),
  };
  const PARTS = { dd: /^(dl|div)$/, dt: /^(dl|div)$/, div: /^dl$/, li: /^(ol|ul)$/, tbody: /^table$/, thead: /^table$/, tfoot: /^table$/, td: /^tr$/, th: /^tr$/, tr: /^(thead|tbody|tfoot|table)$/ };
  const LANDMARK = ['article', 'aside', 'main', 'nav', 'section'].map((t) => `${t}:not([role])`).concat(['article', 'complementary', 'main', 'navigation', 'region'].map((r) => `[role=${r}]`)).join();
  /** What these boxes are called in the list of nodes. */
  const KIND = { listitem: 'item', row: 'item', grid: 'table', treegrid: 'table', iframe: 'frame' };
  const BOX = set('navigation main complementary banner contentinfo form search region dialog alertdialog alert status list listitem table grid treegrid row group radiogroup article menu menubar tablist tabpanel toolbar tree listbox feed log tooltip iframe');

  // Everything is only looked up once for each reading.
  let rough = false;
  let memo = {};
  const once = (kind, el, work) => {
    const known = (memo[kind] ??= new Map());
    let v = known.get(el);
    if (v === undefined) known.set(el, v = work(el));
    return v;
  };

  // ---------------------------------------------------------------- what can be seen

  const up = (el) => el.parentElement ?? el.parentNode?.host ?? null;
  const yes = (v) => v !== null && v.toLowerCase() === 'true';
  const attr = (el, name) => el.getAttribute(name) ?? '';
  const styleOf = (el) => once('style', el, () => {
    const c = getComputedStyle(el);
    const svgText = el.localName === 'text' && el.ownerSVGElement; // small browsers take it for a part of the line
    return { display: svgText && c.display === 'inline' ? 'block' : c.display, visible: c.visibility === 'visible', hand: c.cursor === 'pointer' || (rough && c.cursor === 'auto' && linked(el)), touch: c.pointerEvents !== 'none' };
  });
  /** Every link has a hand over it, unless its style says something else. Small browsers do not know that. */
  const linked = (el) => (/^(a|area)$/.test(el.localName) && el.hasAttribute('href')) || (el.localName === 'input' && el.type === 'image') || (!/^(button|input|select|textarea)$/.test(el.localName) && Boolean(up(el)) && getComputedStyle(up(el)).cursor === 'auto' && styleOf(up(el)).hand);
  const inline = (el) => el.localName !== 'br' && styleOf(el).display === 'inline';
  const inDropdown = (el) => { const s = (el.localName === 'option' || el.localName === 'optgroup') && el.closest('select'); return Boolean(s) && !s.multiple && !(s.size > 1); };
  /** The parts of a drawing that are only there for other parts, and those that are never drawn. */
  const stored = (el) => Boolean(el?.ownerSVGElement) && (/^(defs|symbol|clippath|mask|marker|pattern|filter|lineargradient|radialgradient)$/i.test(el.localName) || stored(el.parentElement));
  const silent = (el) => Boolean(el.ownerSVGElement) && /^(title|desc|stop|metadata)$/.test(el.localName);
  const styled = (el) => once('styled', el, () => styleOf(el).visible && !(rough && (inDropdown(el) || silent(el))) && (el.checkVisibility?.() ?? styleOf(el).display !== 'none'));

  /** Nothing in it could take up room. Small browsers give such elements a size all the same. */
  const REAL = /^(img|input|button|select|textarea|li|td|th|canvas|video|audio|iframe|object|embed|hr|meter|progress|circle|ellipse|line|polygon|polyline|rect|image|use)$/;
  const hollow = (el) => once('hollow', el, () => {
    if (el.localName === 'path') return !/[lhvcsqta]/i.test(attr(el, 'd'));
    if (REAL.test(el.localName)) return false;
    if (el.localName === 'svg') return ['width', 'height'].some((k) => parseFloat(attr(el, k)) === 0);
    for (const side of [0, 1]) { const pen = penAt(el, side); if (pen && draws(pen.get)) return false; }
    const s = getComputedStyle(el);
    if (['borderTopWidth', 'borderBottomWidth', 'paddingTop', 'paddingBottom'].some((k) => parseFloat(s[k]) > 0) || /^url\(/.test(s.content)) return false;
    for (const c of inTree(el)) if (c.nodeType === 3 ? c.data.trim() : c.nodeType === 1 && styleOf(c).display !== 'none' && !/^(absolute|fixed)$/.test(getComputedStyle(c).position) && !hollow(c)) return false;
    return true;
  });
  const sized = (el) => {
    const { width, height } = el.getBoundingClientRect();
    if (!rough) return width > 0 && height > 0;
    return el.localName === 'hr' || (width > 0 && height > 0 && !((height === 5 || width === 5) && hollow(el)) && !stored(el));
  };
  const textSeen = (node) => {
    const r = node.ownerDocument.createRange();
    r.selectNode(node);
    const { width, height } = r.getBoundingClientRect();
    return width > 0 && height > 0;
  };
  const boxOf = (el) => once('box', el, () => {
    const { display } = styleOf(el);
    if (display === 'contents') {
      for (const c of el.childNodes) {
        if (c.nodeType === 1 && boxOf(c).seen) return { seen: true, inline: false };
        if (c.nodeType === 3 && textSeen(c)) return { seen: true, inline: true };
      }
      return { seen: false, inline: false };
    }
    return styled(el) ? { seen: sized(el), inline: display === 'inline' } : { seen: false, inline: false };
  });

  const SILENT = /^(style|script|noscript|template)$/i;
  /** It or something around it is switched off for everybody or for screen readers. */
  const gone = (el) => once('gone', el, () => {
    if ((el.parentElement?.shadowRoot && !el.assignedSlot) || styleOf(el).display === 'none' || yes(el.getAttribute('aria-hidden'))) return true;
    const p = up(el);
    return Boolean(p) && gone(p);
  });
  const hidden = (el) => once('hidden', el, () => {
    if (SILENT.test(el.localName)) return true;
    const slot = el.localName === 'slot';
    if (styleOf(el).display === 'contents' && !slot) return ![...el.childNodes].some((c) => (c.nodeType === 1 ? !hidden(c) : c.nodeType === 3 && textSeen(c)));
    if (!slot && !(el.localName === 'option' && el.closest('select')) && !styled(el)) return true;
    return gone(el);
  });
  /** Some texts are in the code, but the browser does not draw them. */
  const undrawn = (text) => {
    const p = text.parentElement;
    return Boolean(p) && ((p.shadowRoot && !text.assignedSlot) || (p.localName === 'details' && !p.open) || (p.localName === 'option' && attr(p, 'label').trim() !== ''));
  };

  // ------------------------------------------------------------------ what is written

  /** The words of a `content` value: only plain strings and attributes count, and after a slash comes what should be read instead. */
  function quoted(content, el, own, deep = 0) {
    const text = String(content).replace(/var\(\s*(--[^\s,)]+)\s*(?:,((?:[^()]|\([^()]*\))*))?\)/g, (_, name, other = '') => own?.(name) || getComputedStyle(el).getPropertyValue(name) || other);
    if (deep < 5 && /var\(/.test(text)) return quoted(text, el, own, deep + 1);
    let all = text.match(/"(?:[^"\\]|\\[^])*"|'(?:[^'\\]|\\[^])*'|\/|[^\s"'/()]+(?:\((?:[^()"']|"(?:[^"\\]|\\[^])*"|'(?:[^'\\]|\\[^])*'|\([^()]*\))*\))?/g) ?? [];
    if (all.includes('/')) all = all.slice(all.indexOf('/') + 1);
    let s = '';
    for (const t of all) {
      if (/^["']/.test(t)) s += t.slice(1, -1).replace(/\\(?:([0-9a-f]{1,6})\s?|\n|([^]))/gi, (_, hex, c) => (hex ? String.fromCodePoint(Math.min(parseInt(hex, 16), 0x10ffff)) : c ?? ''));
      else if (/^attr\(\s*[\w-]+\s*\)$/.test(t)) s += attr(el, t.slice(5, -1).trim());
      else return '';
    }
    return s;
  }
  /** What the style sheet writes before (0) or after (1) the content of an element. Signs of icon fonts are kept: that is what other agents get to see. */
  const written = (el, side) => once(side ? 'after' : 'before', el, () => {
    if (!side && /^(option|optgroup)$/.test(el.localName) && el.hasAttribute('label')) return '';
    const pen = penAt(el, side);
    const content = pen?.get('content');
    if (!content || content === 'none' || content === 'normal') return '';
    const display = pen.get('display') || 'inline';
    if (display === 'none' || (pen.get('visibility') || (styleOf(el).visible ? '' : 'hidden')) === 'hidden') return '';
    const s = quoted(content, el, pen.own);
    const apart = display !== 'inline' || /absolute|fixed/.test(pen.get('position')) || /left|right/.test(pen.get('float')) || /flex|grid/.test(styleOf(el).display);
    return s && apart ? ` ${s} ` : s;
  });

  /** The children as they are drawn: slots show what was put into them. */
  function inTree(el) {
    const given = el.localName === 'slot' ? el.assignedNodes?.() ?? [] : [];
    if (given.length) return given;
    const own = [];
    for (let c = el.firstChild; c; c = c.nextSibling) if (!c.assignedSlot) own.push(c);
    return el.shadowRoot ? [...own, ...el.shadowRoot.childNodes] : own;
  }
  const byIds = (el, ids) => {
    const root = el.getRootNode();
    const out = new Set();
    for (const id of (ids ?? '').split(/\s+/)) { const e = id && root.querySelector?.(`#${CSS.escape(id)}`); if (e) out.add(e); }
    return [...out];
  };

  // -------------------------------------------------------------------------- roles

  const ABOUT = 'atomic busy controls current describedby details dropeffect flowto grabbed hidden keyshortcuts live owns relevant'.split(' ').map((a) => `aria-${a}`);
  /** Does it have an aria attribute that fits everywhere? */
  const told = (el, role) => ABOUT.some((a) => el.hasAttribute(a)) || (role !== 'generic' && el.hasAttribute('aria-roledescription'))
    || (!NAMELESS.has(role ?? '') && (el.hasAttribute('aria-label') || el.hasAttribute('aria-labelledby')));
  const focusable = (el) => {
    const t = el.localName;
    if (/^(button|input|select|textarea|option|optgroup)$/.test(t) && el.matches(':disabled')) return false;
    if (/^(button|details|select|textarea)$/.test(t) || (/^(a|area)$/.test(t) && el.hasAttribute('href')) || (t === 'input' && el.type !== 'hidden')) return true;
    return el.hasAttribute('tabindex') && !Number.isNaN(Number(attr(el, 'tabindex')));
  };
  const given = (el) => attr(el, 'role').toLowerCase().split(/\s+/).find((r) => ROLES.has(r)) ?? null;
  const withLabel = (el, role) => (el.hasAttribute('aria-label') || el.hasAttribute('aria-labelledby') ? role : null);
  const across = (el, css) => { for (let e = el; e; e = e.getRootNode().host) { const hit = e.closest(css); if (hit) return hit; } return null; };

  function headerRole(th) {
    const scope = attr(th, 'scope').toLowerCase();
    if (/^col(group)?$/.test(scope)) return 'columnheader';
    if (/^row(group)?$/.test(scope)) return 'rowheader';
    const [a, b] = [th.previousElementSibling, th.nextElementSibling];
    const row = th.parentElement?.localName === 'tr' ? th.parentElement : null;
    if (!a && !b) return row && (row.closest('table')?.rows.length ?? 2) <= 1 ? null : 'columnheader';
    if (a?.localName === 'th' && b?.localName === 'th') return 'columnheader';
    if ([a, b].some((e) => e?.localName === 'td' && (e.textContent.trim() || e.children.length))) return 'rowheader';
    return 'columnheader';
  }
  function natural(el) {
    const t = el.localName;
    if (t === 'a' || t === 'area') return el.hasAttribute('href') ? 'link' : null;
    if (t === 'header' || t === 'footer') return across(el, LANDMARK) ? null : t === 'header' ? 'banner' : 'contentinfo';
    if (t === 'form') return withLabel(el, 'form');
    if (t === 'section') return withLabel(el, 'region');
    if (t === 'img') return el.getAttribute('alt') === '' && !el.getAttribute('title') && !told(el, 'img') && Number.isNaN(Number(el.getAttribute('tabindex') ?? NaN)) ? 'presentation' : 'img';
    if (t === 'select') return el.hasAttribute('multiple') || el.size > 1 ? 'listbox' : 'combobox';
    if (t === 'td') return /^(tree)?grid$/.test(given(el.closest('table') ?? el) ?? '') ? 'gridcell' : 'cell';
    if (t === 'th') return headerRole(el);
    if (t === 'input') {
      const k = el.type.toLowerCase();
      if (/^(email|search|tel|text|url|)$/.test(k)) return byIds(el, el.getAttribute('list'))[0]?.localName === 'datalist' ? 'combobox' : k === 'search' ? 'searchbox' : 'textbox';
      return { hidden: null, file: 'button', button: 'button', submit: 'button', reset: 'button', image: 'button', checkbox: 'checkbox', radio: 'radio', number: 'spinbutton', range: 'slider' }[k] ?? (k === 'hidden' ? null : 'textbox');
    }
    return TAGS[t] ?? null;
  }
  /** Who takes the role away from a list or a table takes it away from its parts too. */
  const ownRole = (el) => once('own', el, () => {
    const role = natural(el);
    if (!role) return null;
    for (let e = el; e;) {
      const p = up(e);
      if (!p || !PARTS[e.localName]?.test(p.localName)) break;
      const r = given(p);
      if (/^(none|presentation)$/.test(r ?? '') && !(told(p, r) || focusable(p))) return r;
      e = p;
    }
    return role;
  });
  const role = (el) => once('role', el, () => {
    const g = given(el);
    if (g === 'none' || g === 'presentation') { const own = ownRole(el); if (told(el, own) || focusable(el)) return own; }
    return g ?? ownRole(el);
  });

  // -------------------------------------------------------------------------- names

  const EMPTY = { text: '', by: [] };
  const words = (text, el) => (text ? { text, by: [el] } : EMPTY);
  const joined = (all) => ({ text: all.map((x) => x.text).filter(Boolean).join(' '), by: all.flatMap((x) => x.by) });
  const flat = (s) => s.replace(/[\u200b\u00ad]/g, '').replace(/\s+/g, ' ').trim();
  /** In a label or something else that is only read as the name of another element, and that is hidden itself. */
  const inHidden = (o) => Boolean(o.by?.hidden || o.label?.hidden || o.native?.hidden);
  const byLabels = (labels, o) => joined([...labels].map((l) => alt(l, { done: o.done, label: { hidden: hidden(l) } })));
  const owned = (el, css) => [el, ...byIds(el, el.getAttribute('aria-owns'))].flatMap((e, i) => [...(i && e.matches(css) ? [e] : []), ...e.querySelectorAll(css)]);

  /** What a field that stands in the middle of a label says: "Remind me [10] minutes before". */
  function saysNow(el, r, o) {
    const t = el.localName;
    if (r === 'textbox' || r === 'searchbox') return words(t === 'input' || t === 'textarea' ? shownValue(el) : el.textContent, el);
    if (r === 'combobox' || r === 'listbox') {
      let picked;
      if (t === 'select') picked = el.selectedOptions.length ? [...el.selectedOptions] : [...el.options].slice(0, 1);
      else {
        const list = r === 'combobox' ? owned(el, '*').find((e) => role(e) === 'listbox') : el;
        picked = list ? owned(list, '[aria-selected="true" i]').filter((e) => role(e) === 'option') : [];
      }
      return !picked.length && t === 'input' ? words(el.value, el) : joined(picked.map((e) => alt(e, o)));
    }
    if (/^(progressbar|scrollbar|slider|spinbutton|meter)$/.test(r)) return words(el.getAttribute('aria-valuetext') ?? el.getAttribute('aria-valuenow') ?? attr(el, 'value'), el);
    return r === 'menu' ? EMPTY : null;
  }

  /**
   * What an element is called, and which elements that name was made of.
   * `self`: this is the element that gets the name. `below`: it stands inside of that one.
   */
  function alt(el, o) {
    if (o.done.has(el)) return EMPTY;
    const inner = { ...o, self: false, below: o.self || o.below };
    const t = el.localName;
    if (SILENT.test(t) || (!inHidden(o) && hidden(el))) { o.done.add(el); return EMPTY; }
    const by = el.hasAttribute('aria-labelledby') ? byIds(el, el.getAttribute('aria-labelledby')) : [];
    if (!o.by && by.length) {
      const s = joined(by.map((e) => alt(e, { done: o.done, by: { hidden: hidden(e) } })));
      if (s.text) return s;
    }
    const r = role(el) ?? '';
    if ((o.label || o.by || o.below) && !by.includes(el)) {
      const s = saysNow(el, r, inner);
      if (s) { o.done.add(el); return s; }
    }
    const say = (text) => { o.done.add(el); return words(text, el); };
    const label = attr(el, 'aria-label');
    if (label.trim()) return say(label);
    const child = (name) => { for (const c of el.children) if (c.localName === name) return c; return null; };
    const native = (c) => { o.done.add(el); return alt(c, { ...inner, native: { hidden: hidden(c) } }); };
    const labels = el.labels ?? [];
    if (r !== 'none' && r !== 'presentation') {
      const title = attr(el, 'title');
      if (t === 'input') {
        const k = el.type;
        if (/^(button|submit|reset)$/.test(k)) return say(el.value.trim() ? el.value : { submit: 'Submit', reset: 'Reset' }[k] ?? title);
        if (k === 'file' || k === 'image') {
          if (labels.length && !o.by) { o.done.add(el); return byLabels(labels, o); }
          return say(k === 'file' ? 'Choose File' : [attr(el, 'alt'), title].find((s) => s.trim()) ?? 'Submit');
        }
      }
      if (!by.length) {
        if (/^(button|output|textarea|select|input|meter|progress)$/.test(t)) {
          o.done.add(el);
          if (labels.length) return byLabels(labels, o);
          if (t === 'output') return say(title);
          const hint = t === 'textarea' || (t === 'input' && /^(text|password|number|search|tel|email|url)$/.test(el.type));
          if (t !== 'button') return say(!hint || title ? title : attr(el, 'placeholder'));
        }
        if (t === 'fieldset' || t === 'figure') { const c = child(t === 'fieldset' ? 'legend' : 'figcaption'); return c ? native(c) : say(title); }
      }
      if (t === 'img' || t === 'area') { const a = attr(el, 'alt'); return say(a.trim() ? a : title); }
      if ((t === 'option' || t === 'optgroup') && attr(el, 'label').trim()) return say(attr(el, 'label'));
      if (t === 'table') { const c = child('caption'); if (c) return native(c); if (attr(el, 'summary')) return say(attr(el, 'summary')); }
      if (t === 'svg' || el.ownerSVGElement) {
        o.done.add(el);
        const c = child('title');
        if (c) return alt(c, { ...inner, by: { hidden: hidden(c) } });
        if (t === 'a' && attr(el, 'xlink:title').trim()) return say(attr(el, 'xlink:title'));
      }
    }
    o.done.add(el);
    if (BY_CONTENT.has(r) || (o.below && PASS_ON.has(r)) || (t === 'summary' && !/^(none|presentation)$/.test(r)) || o.by || o.label || o.native) {
      const s = inside(el, inner);
      if (o.self ? s.text.trim() : s.text) { if (s.text.trim()) s.by.push(el); return s; }
    }
    return (!/^(none|presentation)$/.test(r) || t === 'iframe') && attr(el, 'title').trim() ? words(attr(el, 'title'), el) : EMPTY;
  }

  function inside(el, o) {
    let text = written(el, 0);
    const by = [];
    const add = (c) => {
      if (c.nodeType === 3) { if (inHidden(o) || !undrawn(c)) text += c.data; return; }
      if (c.nodeType !== 1) return;
      const s = alt(c, o);
      text += inline(c) ? s.text : ` ${s.text} `;
      by.push(...s.by);
    };
    const slotted = el.localName === 'slot' && el.assignedNodes?.().length;
    inTree(el).forEach(add);
    if (!slotted) for (const e of byIds(el, el.getAttribute('aria-owns'))) if (!e.assignedSlot) add(e);
    return { text: text + written(el, 1), by };
  }
  const called = (el) => once('name', el, () => {
    if (NAMELESS.has(role(el) ?? '')) return EMPTY;
    const s = alt(el, { done: new Set(), self: true });
    return { text: flat(s.text), by: s.by };
  });

  // ----------------------------------------------------------------------- one line

  const shownValue = (el) => (el.type === 'password' ? '•'.repeat(Math.min(8, el.value.length)) : el.value);
  const off = (el) => /^(button|input|select|textarea|option|optgroup)$/.test(el.localName)
    && (el.hasAttribute('disabled') || (el.localName === 'option' && Boolean(el.closest('optgroup[disabled]'))) || (() => { const f = el.closest('fieldset[disabled]'); const l = f?.querySelector(':scope > legend'); return Boolean(f) && !l?.contains(el); })());
  const offByWord = (el) => { for (let e = el; e; e = up(e)) { const v = attr(e, 'aria-disabled').toLowerCase(); if (v === 'true') return true; if (v === 'false') return false; } return false; };
  const active = (el) => {
    let d = el.ownerDocument;
    if (d.activeElement !== el) return false;
    while (d !== D) { const f = d.defaultView?.frameElement; if (!f || f.ownerDocument.activeElement !== f) return false; d = f.ownerDocument; }
    return true;
  };

  /** The states of an element as they are printed, in the usual order. */
  function marks(el, r) {
    const out = [];
    const v = (a) => attr(el, `aria-${a}`).toLowerCase();
    const t = el.localName;
    if (CAN.checked.has(r)) {
      const c = t === 'input' && el.indeterminate ? 'mixed' : t === 'input' && /^(checkbox|radio)$/.test(el.type) ? String(el.checked) : v('checked');
      if (c === 'mixed') out.push('[checked=mixed]'); else if (c === 'true') out.push('[checked]');
    }
    if (CAN.disabled.has(r) && (off(el) || offByWord(el))) out.push('[disabled]');
    if (CAN.expanded.has(r) && (t === 'details' ? el.open : v('expanded') === 'true')) out.push('[expanded]');
    if (active(el)) out.push('[active]');
    if (CAN.invalid.has(r)) { const i = v('invalid'); if (i.trim() && i !== 'false') out.push(i === 'grammar' || i === 'spelling' ? `[invalid=${i}]` : '[invalid]'); }
    if (CAN.level.has(r)) { const l = Number(/^h([1-6])$/.exec(t)?.[1] ?? (attr(el, 'aria-level') || NaN)); if (Number.isInteger(l) && l >= 1) out.push(`[level=${l}]`); }
    if (r === 'button') { if (v('pressed') === 'mixed') out.push('[pressed=mixed]'); else if (v('pressed') === 'true') out.push('[pressed]'); }
    if (CAN.required.has(r) && ((/^(input|textarea|select)$/.test(t) && el.hasAttribute('required')) || v('required') === 'true')) out.push('[required]');
    if (CAN.selected.has(r) && (t === 'option' ? el.selected : v('selected') === 'true')) out.push('[selected]');
    return out;
  }

  /** The address of a link, as short as it can be without leading somewhere else. */
  function address(href, base) {
    if (/^data:/i.test(href)) return href.replace(/^(data:[^,]{0,60})[^,]*,.*$/s, '$1,…');
    let url;
    try { url = new URL(href, base); } catch { return href; }
    const same = (s) => { try { return new URL(s, base).href === url.href; } catch { return false; } };
    if (url.href.startsWith(base) && same(url.href.slice(base.length))) return url.href.slice(base.length);
    const path = url.pathname + url.search + url.hash;
    return url.origin === new URL(base).origin && same(path) ? path : url.href;
  }

  // ----------------------------------------------------------------- from page to tree

  /** @returns {{role: string, name: string, kids: object[], props: object, el: Element, ref: number, hand: boolean, active: boolean, made: number[], loose: Element[]}} */
  const node = (el, r, name, ref) => ({ role: r, name, kids: [], props: {}, el, ref, hand: false, active: false, made: [], loose: [], press: false });

  function nodeFor(el) {
    const { seen, inline: flows } = boxOf(el);
    const st = styleOf(el);
    if (/^(i?frame)$/.test(el.localName)) return { ...node(el, 'iframe', '', seen ? numberOf(el) : 0), hand: st.hand, active: active(el) };
    const r = role(el) ?? 'generic';
    if (r === 'none' || r === 'presentation') return null;
    if (r === 'generic' && flows && el.childNodes.length === 1 && el.firstChild.nodeType === 3) return null;
    const n = { ...node(el, r, called(el).text, seen && st.touch ? numberOf(el) : 0), hand: st.hand, active: active(el) };
    if (/^(input|textarea)$/.test(el.localName) && !/^(checkbox|radio|file)$/.test(el.type)) n.kids.push({ t: shownValue(el), el });
    return n;
  }

  /** One page or one frame as a tree. */
  function grow(body) {
    const root = node(body, 'fragment', '', 0);
    const met = new Set();
    const nodes = new Map();
    /** Everything with a hand over it that has none around it, and where its text went. */
    const hands = [];
    const homes = new Map();
    /** Elements that are switched off are not drawn, but what a style sheet writes at them is told all the same. */
    const leak = (at, el) => {
      const put = (t) => { if (t) at.kids.push({ t, el: at.el }); };
      const space = inline(el) ? '' : ' ';
      put(space + written(el, 0));
      for (const c of inTree(el)) if (c.nodeType === 1) leak(at, c);
      put(written(el, 1) + space);
    };
    const visit = (at, it, around) => {
      if (met.has(it)) return;
      met.add(it);
      if (it.nodeType === 3) { if (it.data && around && at.role !== 'textbox' && !undrawn(it)) at.kids.push({ t: it.data, el: it.parentElement ?? at.el }); return; }
      if (it.nodeType !== 1) return;
      const st = styleOf(it);
      if (st.display === 'none' && !(it.localName === 'option' && it.closest('select')) && it.localName !== 'slot') { if (penOf(it)) leak(at, it); else at.kids.push({ t: ' ', el: at.el }); return; }
      const shows = !hidden(it) || boxOf(it).seen;
      const n = shows ? nodeFor(it) : null;
      if (n) {
        if (yes(it.getAttribute('aria-hidden'))) n.props['aria-hidden'] = true;
        nodes.set(it, n);
        at.kids.push(n);
      } else homes.set(it, at);
      if (shows && st.hand && it !== body) { const p = up(it); if (!p || !styleOf(p).hand) hands.push(it); }
      const to = n ?? at;
      const space = inline(it) ? '' : ' ';
      const put = (t) => { if (t) to.kids.push({ t, el: it }); };
      put(space);
      put(written(it, 0));
      for (const c of inTree(it)) visit(to, c, shows);
      if (it.hasAttribute('aria-owns')) for (const id of attr(it, 'aria-owns').split(/\s+/)) { const e = id && it.ownerDocument.getElementById(id); if (e) visit(to, e, shows); }
      put(written(it, 1));
      put(space);
      if (to.role === 'link' && it.hasAttribute('href')) to.props.url = address(attr(it, 'href'), it.ownerDocument.baseURI);
      if (to.role === 'textbox' && it.hasAttribute('placeholder') && attr(it, 'placeholder') !== to.name) to.props.placeholder = attr(it, 'placeholder');
      if (n?.ref) n.made = [...new Set(called(it).by)].filter((e) => e !== it && nodes.get(e)?.ref).map((e) => nodes.get(e).ref);
    };
    visit(root, body, true);
    for (const el of presses(hands, nodes, body)) { const n = nodes.get(el); if (n) n.press = true; else homes.get(el)?.loose.push(el); }
    return root;
  }

  // ----------------------------------------------------------- what can be pressed

  const REALLY = 'a[href],button,input,select,textarea,summary,[role=button],[role=link],[role=checkbox],[role=tab],[role=option],[role=menuitem],[role=switch],[role=radio]';
  /** A control that says what it is: a real button, a link, a field. */
  const real = (el) => once('real', el, () => { const r = roleOf(el); return CONTROL.has(r) && r !== 'clickable' && !(r === 'option' && el.closest('select')) && !(r === 'listbox' && el.localName !== 'select') ? r : ''; });
  /** The items of a home-made menu, or the days of a month. */
  const itemsOf = (el) => {
    let box = el;
    for (let d = 0; d < 4 && box.children.length === 1; d++) box = box.children[0];
    return [...box.children].filter((c) => boxOf(c).seen && clean(c.textContent)).flatMap((c) => (listInside(c) ? itemsOf(c) : [c]));
  };

  /** Plain things that show a hand under the mouse are there to be pressed, if they are not only the box around something else. */
  function presses(hands, nodes, body) {
    const out = [];
    for (const el of hands) {
      if (real(el) || !boxOf(el).seen || !styleOf(el).touch) continue;
      let within = false;
      for (let e = up(el); e && !within; e = up(e)) within = Boolean(real(e));
      if (within || (el.localName === 'label' && el.control && nodes.get(el.control)?.ref)) continue;
      const inner = [...el.querySelectorAll(REALLY)].filter((e) => boxOf(e).seen);
      if (!inner.length && listInside(el)) { out.push(...itemsOf(el)); continue; }
      const r = inner.length ? el.getBoundingClientRect() : null;
      if (inner.some((e) => /^(input|select|textarea)$/.test(e.localName)) || inner.length > 8 || (inner.length === 1 && clean(textIn(inner[0])) === clean(textIn(el)))
        || (r && (el.parentElement === body || r.width * r.height > innerWidth * innerHeight * 0.4)) || el.getElementsByTagName('*').length >= 60) continue;
      out.push(el);
    }
    return out;
  }

  // -------------------------------------------------------------- the tree, shortened

  const isText = (k) => k.t !== undefined;
  const bald = (n) => n.role === 'generic' && !Object.keys(n.props).length;

  /** Playwright leaves out what is told twice. The order of these steps matters, because one looks at what the other has left. */
  function shorten(root) {
    const pending = new Set();
    const above = [];
    const pointed = (n) => n.ref && n.hand && !above.some((a) => a.ref && a.hand);
    const enter = (n) => {
      if (!n.ref) return;
      for (const r of n.made) pending.add(r);
      if (!(n.role === 'generic' && n.kids.every(isText))) pending.delete(n.ref);
    };
    const join = (n) => {
      const kids = [];
      let line = null;
      const end = () => { if (line) { line.t = flat(line.t); if (line.t) kids.push(line); } line = null; };
      for (const k of n.kids) {
        if (!isText(k)) { end(); kids.push(k); } else if (!line) line = { ...k }; else { if (!line.t.trim()) line.el = k.el; line.t += k.t; }
      }
      end();
      n.kids = kids.length === 1 && isText(kids[0]) && kids[0].t === n.name ? [] : kids;
    };
    /** Something to press whose own line is gone is remembered at the line that has its text now. */
    const hand = (n, to) => { to.loose.push(...n.loose, ...(n.press ? [n.el] : [])); };
    /** What is left of a node: itself, only what is in it, or nothing. */
    const leave = (n) => {
      join(n);
      if (n.role === 'img' && !n.name && !n.kids.length && !pointed(n)) return [];
      if (n.ref && n.made.length) {
        if (!TITLED.has(n.role) && n.made.every((r) => !pending.has(r))) n.name = '';
        else for (const r of n.made) pending.delete(r);
      }
      if (bald(n) && n.kids.length === 1 && !isText(n.kids[0])) {
        const [c] = n.kids;
        if (bald(c) && !c.name && !c.active && c.kids.length === 1 && isText(c.kids[0])) { hand(c, n); n.kids = c.kids; }
      }
      const p = above[above.length - 1];
      if (p?.name && bald(n) && !n.active) {
        const text = n.name ? (n.kids.length ? '' : n.name) : n.kids.length === 1 && isText(n.kids[0]) ? n.kids[0].t : '';
        if (text && text === p.name) { if (n.ref) pending.add(n.ref); hand(n, p); return []; }
      }
      if (n.role === 'generic' && !n.name && n.kids.length <= 1 && n.kids.every((k) => !isText(k) && k.ref) && (n.kids.length || !pointed(n))) {
        const [k] = n.kids;
        if (k) { k.loose.push(...n.loose); if (n.press && !real(k.el)) k.press = true; }
        return n.kids;
      }
      return [n];
    };
    const go = (n) => {
      const kids = [];
      above.push(n);
      for (const k of n.kids) { if (isText(k)) kids.push(k); else { enter(k); go(k); kids.push(...leave(k)); } }
      above.pop();
      n.kids = kids;
    };
    go(root);
    join(root);
    return root;
  }

  // ------------------------------------------------------------------------- printing

  const NOT_PLAIN = /^\s|\s$|[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f]|^-|[\n:](\s|$)|\s#|[\n\r]|^[&*\],?!>|@"'#%]|[{}`]|^\[|^[-+]?\.(inf|nan)$/i;
  const unclear = (s) => !s || NOT_PLAIN.test(s) || !Number.isNaN(Number(s)) || /^(y|n|yes|no|true|false|on|off|null|~)$/i.test(s);
  const asKey = (s) => (unclear(s) ? `'${s.replace(/'/g, "''")}'` : s);
  const asValue = (s) => (unclear(s) ? `"${s.replace(/[\\"\x00-\x1f\x7f-\x9f]/g, (c) => ({ '\\': '\\\\', '"': '\\"', '\b': '\\b', '\f': '\\f', '\n': '\\n', '\r': '\\r', '\t': '\\t' })[c] ?? `\\x${c.charCodeAt(0).toString(16).padStart(2, '0')}`)}"` : s);

  /** The marks of a line, in the words of the normal reader. */
  const STATE = { '[checked]': 'checked', '[checked=mixed]': 'mixed', '[pressed]': 'on', '[pressed=mixed]': 'mixed', '[selected]': 'selected', '[expanded]': 'open', '[disabled]': 'disabled', '[required]': 'required', '[invalid]': 'invalid', '[active]': 'focused' };

  /** Writes the tree down: as lines for reading, and as a list of what is on the page. */
  function print(root, out, lines, depth, p) {
    const speak = (s) => clean(s.replace(/[\ue000-\uf8ff\u{f0000}-\u{10ffff}]/gu, ''));
    const keep = (n) => { out.push(n); return out.length - 1; };
    /** Only what stands in the lines: no name and no state that this page keeps to itself. */
    const about = (el, i, given_, ref, m) => {
      const states = m.map((x) => STATE[x]).filter(Boolean);
      const n = { k: 'control', i, p: -1, r: given_, n: cut(speak(called(el).text || (given_ === 'clickable' ? textIn(el) : '')), 160) };
      if (!ref) n.off = true;
      const v = valueOf(el, given_);
      if (v) n.v = cut(v, 200);
      if (states.length) n.s = states;
      if (el.localName === 'select') n.o = [...el.options].slice(0, 60).map((o) => cut(clean(o.label || o.textContent), 60));
      const ph = clean(el.getAttribute('placeholder'));
      if (ph && ph !== n.n) n.ph = cut(ph, 80);
      if (el.hasAttribute('aria-haspopup')) n.pop = el.getAttribute('aria-haspopup') || 'true';
      return n;
    };
    const place = (n, el) => {
      const r = el.getBoundingClientRect();
      n.b = [Math.round(r.x), Math.round(r.y), Math.round(r.width), Math.round(r.height)];
      n.on = n.b[1] < innerHeight && n.b[1] + n.b[3] > 0 && n.b[0] < innerWidth && n.b[0] + n.b[2] > 0;
      return n;
    };
    /** A grid is full of cells. Only those count that can be pressed themselves. */
    const isCell = (n) => n.role === 'gridcell' && !n.press && !(n.hand && n.ref) && (n.el.querySelector('a[href],button,input') || clean(n.el.textContent).length > 24);

    const text = (k, at, pad) => {
      if (pad !== null) lines.push(`${pad}- text: ${asValue(k.t)}`);
      const t = speak(k.t);
      if (t) keep({ k: 'text', p: at, t, i: numberOf(k.el, true) });
    };
    const one = (n, d, at, hands) => {
      const pad = '  '.repeat(d);
      const { el, ref } = n;
      const hand = Boolean(ref) && n.hand && hands;
      let key = n.role;
      if (n.name && n.name.length <= 900) key += ` ${JSON.stringify(n.name)}`;
      const m = marks(el, n.role);
      if (n.props['aria-hidden']) m.push('[aria-hidden]');
      if (ref) m.push(`[ref=${ref}]`);
      if (hand) m.push('[cursor=pointer]');
      key = `${pad}- ${asKey(key + m.map((x) => ` ${x}`).join(''))}`;

      // What it is for whoever acts on the page.
      const i = numberOf(el);
      const r = real(el);
      const only = n.kids.length === 1 && isText(n.kids[0]) ? n.kids[0] : null;
      const inList = el.localName === 'option' && el.closest('select');
      let me = at;
      if (!inList) {
        if (r && !isCell(n) && !n.press) {
          const c = about(el, i, r, ref, m);
          if (n.props.url !== undefined) c.u = cut(n.props.url, 200);
          // One can write in it, but the page does not say that it is a field.
          if (r === 'textbox' && n.role === 'generic') c.bare = true;
          me = keep(place({ ...c, p: at }, el));
        } else if (n.press) me = keep(place({ ...about(el, i, 'clickable', ref, m), p: at }, el));
        else if (n.role === 'heading') me = keep({ k: 'heading', i, p: at, l: Number(attr(el, 'aria-level')) || Number(el.localName[1]) || 2, n: cut(speak(called(el).text), 200) });
        else if (n.role === 'img' && n.name && !n.kids.length) me = keep({ k: 'text', i, p: at, t: `image: ${cut(speak(n.name), 120)}` });
        else if (only && !BOX.has(n.role)) me = keep({ k: 'text', i, p: at, t: speak(only.t) });
        else {
          const b = { k: 'box', i, p: at, r: KIND[n.role] ?? n.role };
          const name = speak(called(el).text);
          if (name && !/^(listitem|row|cell)$/.test(n.role)) b.n = cut(name, 100);
          if (n.role === 'dialog' || n.role === 'alertdialog') b.top = true;
          me = keep(b);
        }
        if (!ref && !out[me].off && me !== at) out[me].off = true;
      }
      const below = [];
      if (n.props.url !== undefined) below.push(`/url: ${asValue(n.props.url)}`);
      if (n.props.placeholder !== undefined) below.push(`/placeholder: ${asValue(n.props.placeholder)}`);
      let page = null;
      if (n.role === 'iframe' && ref) {
        try { page = el.contentDocument; } catch { /* another site */ }
        const from = page?.baseURI ?? el.src;
        if (from) below.push(`/baseURI: ${asValue(from)}`);
      }
      const box = out[me]?.k;
      if (only && !below.length) {
        lines.push(`${key}: ${asValue(only.t)}`);
        if (!inList && box !== 'text' && !(box === 'control' && clean(out[me].v || out[me].n) === speak(only.t))) text(only, me, null);
      } else {
        const start = lines.length;
        lines.push(key);
        for (const b of below) lines.push(`${pad}  - ${b}`);
        for (const k of n.kids) if (isText(k)) { if (inList) lines.push(`${pad}  - text: ${asValue(k.t)}`); else text(k, me, `${pad}  `); } else one(k, d + 1, me, hands && !hand);
        if (page?.body) print(shorten(grow(page.body)), out, lines, d + 1, me);
        if (lines.length > start + 1) lines[start] += ':';
      }
      loose(n, me);
    };
    /** Known to whoever looks closely, but without a line of its own. */
    const loose = (n, at) => { for (const el of new Set(n.loose)) keep(place({ ...about(el, numberOf(el), 'clickable', 1, []), flat: true, p: at }, el)); };
    for (const k of root.kids) if (isText(k)) text(k, p, '  '.repeat(depth)); else one(k, depth, p, true);
    loose(root, p);
  }

  /** The frames around an element, from the outside in, each the way Playwright finds it. */
  const framesOf = (el) => {
    const out = [];
    for (let d = el.ownerDocument; d !== D;) {
      const f = d.defaultView?.frameElement;
      if (!f) break;
      d = f.ownerDocument;
      const css = ['id', 'name', 'title', 'src'].filter((a) => attr(f, a)).map((a) => `iframe[${a}=${JSON.stringify(attr(f, a))}]`);
      const all = [...d.querySelectorAll('iframe')];
      out.unshift(css.find((c) => { try { return d.querySelectorAll(c).length === 1; } catch { return false; } }) ?? `iframe >> nth=${all.indexOf(f)}`);
    }
    return out;
  };
  /** What Playwright calls the elements with these numbers: role, name, frames. Empty if it knows no role. */
  P.called = (numbers, small = false) => {
    rough = small;
    memo = {};
    fresh(true);
    const all = numbers.map((n) => { const el = P.elementOf(n); return el ? [role(el) ?? '', called(el).text.slice(0, 900), framesOf(el)] : ['', '', []]; });
    memo = {};
    fresh();
    return all;
  };

  /** @param {boolean} [small] this browser gives empty elements a size and calls options of a closed list visible */
  P.plain = (small = false) => {
    rough = small;
    memo = {};
    fresh(true);
    const [nodes, lines] = [[], []];
    const body = D.body || D.documentElement;
    if (body) print(shorten(grow(body)), nodes, lines, 0, -1);
    memo = {};
    fresh();
    return { url: location.href, title: clean(D.title), ready: D.readyState, nodes, lines, pictures: D.querySelectorAll('canvas,video').length, elements: D.getElementsByTagName('*').length };
  };
}
