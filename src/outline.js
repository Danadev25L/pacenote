/**
 * Puts the flat list from the page back into shape: which section, which row,
 * which part of the page does each control belong to?
 */
const REGION = new Set(['navigation', 'main', 'complementary', 'banner', 'contentinfo', 'form', 'search', 'dialog', 'alertdialog', 'popup', 'region']);

export function outline(snap) {
  const { nodes } = snap;
  const kids = nodes.map(() => []);
  const roots = [];
  const info = nodes.map((n, at) => ({ at, item: -1, list: -1, region: -1, top: false, section: -1, inside: -1 }));
  let headings = [];
  nodes.forEach((n, at) => {
    if (n.p >= 0) kids[n.p].push(at); else roots.push(at);
    const me = info[at];
    if (n.p >= 0) {
      const up = info[n.p];
      const box = nodes[n.p];
      me.item = box.k === 'box' && box.r === 'item' ? n.p : up.item;
      me.list = box.k === 'box' && (box.r === 'list' || box.r === 'table' || box.r === 'listbox' || box.r === 'menu') ? n.p : up.list;
      me.region = box.k === 'box' && REGION.has(box.r) ? n.p : up.region;
      me.top = up.top || Boolean(box.top);
      me.inside = box.k === 'control' ? n.p : up.inside;
    }
    if (n.top) me.top = true;
    // The heading that counts is the last one that is not shut away in some other row.
    headings = headings.filter((h) => info[h].item === -1 || isInside(nodes, at, info[h].item));
    me.section = headings.length ? headings[headings.length - 1] : -1;
    if (n.k === 'heading') { headings = headings.filter((h) => nodes[h].l < n.l); headings.push(at); }
  });
  return { nodes, kids, roots, info };
}

export function isInside(nodes, at, box) {
  for (let p = at; p >= 0; p = nodes[p].p) if (p === box) return true;
  return false;
}

/** All texts and names below a node, in reading order. */
export function textBelow(o, at, max = 400) {
  let s = '';
  const go = (i) => {
    if (s.length > max) return;
    const n = o.nodes[i];
    s += ` ${n.k === 'text' ? n.t : n.n || ''}${n.v ? ` ${n.v}` : ''}`;
    if (n.k !== 'control') o.kids[i].forEach(go);
  };
  o.kids[at].forEach(go);
  return s.trim().slice(0, max);
}

/** Marks that lead to a footnote, such as [4] or [note 1]. */
const FOOTNOTE = /^\[[^\]]{1,16}\]$/;

/**
 * The page line by line. A line with links in it comes from the page in pieces ("MIT", " or ", "Apache-2.0"),
 * here it is whole again. Buttons and fields always stand for themselves.
 * @returns {{at: number, text: string, parts: [number, number][]}[]} `parts`: where each piece begins, and its node
 */
export function lines(o) {
  const out = [];
  let cur = null;
  let gap = '';
  const end = () => { if (cur) cur.text += gap.trimEnd(); cur = null; gap = ''; };
  o.nodes.forEach((n, at) => {
    if (n.k === 'box') { end(); return; }
    if (o.info[at].inside >= 0) return;
    const text = String((n.k === 'text' ? n.t : n.k === 'heading' ? n.n : n.v || n.n) ?? '').replace(/[\s\u00a0]+/g, ' ').trim();
    if (n.j === undefined) end(); else gap = (gap + n.j).replace(/ {2,}/g, ' ');
    const flows = n.k === 'text' ? !/^image( text)?: /.test(text) : n.k === 'control' && (n.r === 'link' || n.r === 'clickable') && !n.v;
    if (cur && flows) {
      if (!FOOTNOTE.test(text)) { cur.text += gap; cur.parts.push([cur.text.length, at]); cur.text += text; gap = ''; }
    } else {
      end();
      const line = { at, text, parts: [[0, at]] };
      out.push(line);
      if (flows) cur = line;
    }
    if (flows) gap += n.e || '';
  });
  end();
  return out;
}
