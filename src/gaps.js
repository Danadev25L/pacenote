/**
 * Small things that Lightpanda does not have yet and that pages count on.
 * It runs inside the page, before the page's own scripts, and leaves alone what is there.
 */
export function gaps() {
  const add = (o, name, value) => { if (o && !(name in o)) Object.defineProperty(o, name, { value, configurable: true, writable: true }); };
  const none = () => [][Symbol.iterator]();
  const fonts = document.fonts && Object.getPrototypeOf(document.fonts);
  for (const [name, f] of Object.entries({ forEach() {}, keys: none, values: none, entries: none, has: () => false, delete: () => false, clear() {} })) add(fonts, name, f);
  add(fonts, Symbol.iterator, none);
  add(Document.prototype, 'getAnimations', () => []);
  for (const name of ['moveBy', 'moveTo', 'resizeBy', 'resizeTo']) add(window, name, () => {});
  for (const type of [HTMLInputElement, HTMLSelectElement]) add(type.prototype, 'showPicker', () => {});

  // The keys go to the field that has the focus. Selecting the text of a field gives it the focus, and so does "autofocus" once the page is there.
  for (const { prototype: field } of [HTMLInputElement, HTMLTextAreaElement]) { const { select } = field; if (select) field.select = function () { if (document.activeElement !== this) this.focus(); select.call(this); }; }
  addEventListener('load', () => setTimeout(() => { if (document.activeElement === document.body) document.querySelector('[autofocus]')?.focus(); }));

  // Style sheets that import others: nobody follows the `@import`, so what those sheets hide would show. A <link> in front does the same.
  const followed = new Set();
  const follow = (sheet) => {
    const owner = sheet?.ownerNode;
    let rules = [];
    try { rules = owner?.isConnected ? sheet.cssRules : []; } catch { /* a sheet from another site */ }
    for (const r of rules) {
      if (r.type === 1 || r.styleSheet) break; // imports come first, and a browser that follows them needs no help
      const [, , address, rest] = /^@import\s+(?:url\(\s*)?(["']?)([^"')]+)\1\s*\)?([^;]*)/.exec(r.type === 3 ? r.cssText : '') ?? [];
      if (!address || followed.size > 60) continue;
      try {
        const { href } = new URL(address, sheet.href || document.baseURI);
        if (followed.has(href)) continue;
        followed.add(href);
        const link = Object.assign(document.createElement('link'), { rel: 'stylesheet', href });
        const media = rest.replace(/\b(?:layer|supports)\b(?:\([^)]*\))?/g, '').trim();
        if (media) link.setAttribute('media', media);
        owner.before(link);
      } catch { /* not an address */ }
    }
  };
  const all = () => { for (const sheet of [...document.styleSheets]) follow(sheet); };
  document.addEventListener('load', (e) => { if (e.target?.localName === 'link') follow(e.target.sheet); }, true);
  document.addEventListener('DOMContentLoaded', all);
  addEventListener('load', all);
}
