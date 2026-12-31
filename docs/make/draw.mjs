/**
 * What the pictures are made of: letters as outlines, roads made of lines and arcs, and a sheet that holds them.
 * GitHub shows an SVG as a picture and loads no fonts for it, so every letter is drawn as a shape.
 */
import { readFileSync } from 'node:fs';

// ------------------------------------------------------------------ text

const FONTS = new URL('./fonts/', import.meta.url);

/** Reads a TrueType file: outlines, widths, and the pairs of letters that stand closer together. */
class Font {
  constructor(file) {
    this.id = file.replace(/[^A-Z]/g, '').toLowerCase();
    this.paths = new Map();
    const b = this.b = readFileSync(new URL(file, FONTS));
    this.at = {};
    for (let i = 0; i < b.readUInt16BE(4); i++) this.at[b.toString('latin1', 12 + i * 16, 16 + i * 16)] = b.readUInt32BE(20 + i * 16);
    this.em = b.readUInt16BE(this.at.head + 18);
    this.long = b.readInt16BE(this.at.head + 50);
    this.wides = b.readUInt16BE(this.at.hhea + 34);
    this.map = this.#cmap();
    this.pairs = this.at.GPOS ? this.#kerning() : [];
  }

  #cmap() {
    const { b, at } = this;
    const map = new Map();
    for (let i = 0; i < b.readUInt16BE(at.cmap + 2); i++) {
      const t = at.cmap + b.readUInt32BE(at.cmap + 8 + i * 8);
      if (b.readUInt16BE(t) !== 4) continue;
      const n = b.readUInt16BE(t + 6);
      for (let s = 0; s < n; s += 2) {
        const [end, start, delta, range] = [14, 16 + n, 16 + 2 * n, 16 + 3 * n].map((o) => b.readUInt16BE(t + o + s));
        for (let c = start; c <= end && c < 0xffff; c++) {
          const g = range ? b.readUInt16BE(t + 16 + 3 * n + s + range + 2 * (c - start)) : c;
          if (g) map.set(c, (g + delta) & 0xffff);
        }
      }
    }
    return map;
  }

  /** Pair kerning from the GPOS table, the only layout rule that is needed here. */
  #kerning() {
    const { b } = this;
    const u = (o) => b.readUInt16BE(o);
    const covered = (o) => {
      const m = new Map();
      if (u(o) === 1) for (let i = 0; i < u(o + 2); i++) m.set(u(o + 4 + 2 * i), i);
      else for (let i = 0; i < u(o + 2); i++) for (let g = u(o + 4 + 6 * i), k = u(o + 8 + 6 * i); g <= u(o + 6 + 6 * i); g++) m.set(g, k++);
      return m;
    };
    const classes = (o) => {
      const m = new Map();
      if (u(o) === 1) for (let i = 0; i < u(o + 4); i++) m.set(u(o + 2) + i, u(o + 6 + 2 * i));
      else for (let i = 0; i < u(o + 2); i++) for (let g = u(o + 4 + 6 * i); g <= u(o + 6 + 6 * i); g++) m.set(g, u(o + 8 + 6 * i));
      return m;
    };
    const bits = (x) => { let n = 0; for (; x; x &= x - 1) n++; return n; };
    const table = this.at.GPOS;
    const [features, lookups] = [table + u(table + 6), table + u(table + 8)];
    const wanted = new Set();
    for (let i = 0; i < u(features); i++) if (b.toString('latin1', features + 2 + 6 * i, features + 6 + 6 * i) === 'kern') { const f = features + u(features + 6 + 6 * i); for (let k = 0; k < u(f + 2); k++) wanted.add(u(f + 4 + 2 * k)); }
    const out = [];
    for (const l of wanted) {
      const t = lookups + u(lookups + 2 + 2 * l);
      for (let i = 0; i < u(t + 4); i++) {
        let s = t + u(t + 6 + 2 * i);
        let kind = u(t);
        if (kind === 9) { kind = u(s + 2); s += b.readUInt32BE(s + 4); }
        if (kind !== 2 || !(u(s + 4) & 4)) continue;
        const cover = covered(s + u(s + 2));
        const [size, skip] = [2 * (bits(u(s + 4)) + bits(u(s + 6))), 2 * bits(u(s + 4) & 3)];
        if (u(s) === 1) {
          out.push((a, c) => {
            if (!cover.has(a)) return undefined;
            const set = s + u(s + 10 + 2 * cover.get(a));
            for (let k = 0; k < u(set); k++) { const p = set + 2 + k * (2 + size); if (u(p) === c) return b.readInt16BE(p + 2 + skip); }
            return undefined;
          });
        } else {
          const [one, two, wide] = [classes(s + u(s + 8)), classes(s + u(s + 10)), u(s + 14)];
          out.push((a, c) => (cover.has(a) ? b.readInt16BE(s + 16 + ((one.get(a) || 0) * wide + (two.get(c) || 0)) * size + skip) : undefined));
        }
      }
    }
    return out;
  }

  glyph(char) { return this.map.get(char.codePointAt(0)) ?? 0; }
  advance(g) { return this.b.readUInt16BE(this.at.hmtx + 4 * Math.min(g, this.wides - 1)); }
  kern(a, c) { for (const f of this.pairs) { const k = f(a, c); if (k !== undefined) return k; } return 0; }

  /** The outline of a glyph as path data, in the units of the font. */
  outline(g) {
    const { b, at } = this;
    const [from, to] = [g, g + 1].map((i) => at.glyf + (this.long ? b.readUInt32BE(at.loca + 4 * i) : 2 * b.readUInt16BE(at.loca + 2 * i)));
    if (from === to) return [];
    const n = b.readInt16BE(from);
    let p = from + 10;
    if (n < 0) {
      const all = [];
      for (let flags = 32; flags & 32;) {
        flags = b.readUInt16BE(p);
        const part = this.outline(b.readUInt16BE(p + 2));
        const [dx, dy] = flags & 1 ? [b.readInt16BE(p + 4), b.readInt16BE(p + 6)] : [b.readInt8(p + 4), b.readInt8(p + 5)];
        p += flags & 1 ? 8 : 6;
        const f = () => { p += 2; return b.readInt16BE(p - 2) / 16384; };
        let m = [1, 0, 0, 1];
        if (flags & 8) { const s = f(); m = [s, 0, 0, s]; } else if (flags & 64) m = [f(), 0, 0, f()]; else if (flags & 128) m = [f(), f(), f(), f()];
        all.push(...part.map((c) => c.map(([x, y, on]) => [x * m[0] + y * m[2] + dx, x * m[1] + y * m[3] + dy, on])));
      }
      return all;
    }
    const ends = Array.from({ length: n }, (_, i) => b.readUInt16BE(p + 2 * i));
    p += 2 * n;
    p += 2 + b.readUInt16BE(p);
    const flags = [];
    while (flags.length <= ends[n - 1]) { const f = b[p++]; flags.push(f); if (f & 8) for (let k = b[p++]; k > 0; k--) flags.push(f); }
    const read = (short, same) => { let v = 0; return flags.map((f) => { if (f & short) v += f & same ? b[p++] : -b[p++]; else if (!(f & same)) { v += b.readInt16BE(p); p += 2; } return v; }); };
    const xs = read(2, 16);
    const ys = read(4, 32);
    return ends.map((end, i) => flags.slice(i ? ends[i - 1] + 1 : 0, end + 1).map((f, k) => { const j = (i ? ends[i - 1] + 1 : 0) + k; return [xs[j], ys[j], f & 1]; }));
  }

  path(g) {
    if (!this.paths.has(g)) this.paths.set(g, this.#path(g));
    return this.paths.get(g);
  }

  /** Two curve points without a corner between them have one in the middle. */
  #path(g) {
    return this.outline(g).map((c) => {
      const mid = (a, z) => [(a[0] + z[0]) / 2, (a[1] + z[1]) / 2, 1];
      const all = c.flatMap((q, i) => { const next = c[(i + 1) % c.length]; return q[2] || next[2] ? [q] : [q, mid(q, next)]; });
      const start = all.findIndex((q) => q[2]);
      const l = [...all.slice(start), ...all.slice(0, start), all[start]];
      const say = ([x, y]) => `${Math.round(x)} ${Math.round(-y)}`;
      let d = `M${say(l[0])}`;
      for (let i = 1; i < l.length; i++) d += l[i][2] ? `L${say(l[i])}` : `Q${say(l[i])} ${say(l[++i])}`;
      return `${d}Z`;
    }).join('');
  }

  /** @returns {{x: number, g: number}[]} the places of the letters, in the units of the font */
  set(text, spacing = 0) {
    let x = 0;
    let last = -1;
    const out = [];
    for (const c of text) {
      const g = this.glyph(c);
      if (!g) throw new Error(`The font has no "${c}"`);
      if (last >= 0) x += this.kern(last, g);
      out.push({ x, g });
      x += this.advance(g) + spacing * this.em;
      last = g;
    }
    out.wide = x - spacing * this.em;
    return out;
  }

  width(text, size, spacing = 0) { return (this.set(text, spacing).wide * size) / this.em; }
}

/** Both families come from road signs: Barlow from the signs and car plates of California, Overpass from Highway Gothic. */
export const fonts = {
  head: new Font('BarlowCondensed-Bold.ttf'),
  label: new Font('BarlowCondensed-SemiBold.ttf'),
  body: new Font('Barlow-Regular.ttf'),
  strong: new Font('Barlow-SemiBold.ttf'),
  mono: new Font('OverpassMono-Regular.ttf'),
  code: new Font('OverpassMono-SemiBold.ttf'),
};

// ----------------------------------------------------------------- roads

const rad = (deg) => (deg * Math.PI) / 180;

/** A pen that only knows straight lines and arcs, as a road does. 0 is east, 90 is south. */
export class Pen {
  constructor(x, y, heading = 0) { this.x = x; this.y = y; this.h = heading; this.start = [x, y]; this.curves = []; }

  go(d) {
    const [dx, dy] = [Math.cos(rad(this.h)) * d, Math.sin(rad(this.h)) * d];
    return this.#to([this.x + dx / 3, this.y + dy / 3, this.x + (2 * dx) / 3, this.y + (2 * dy) / 3, this.x + dx, this.y + dy]);
  }

  left(r, deg = 90) { return this.#arc(r, deg, -1); }
  right(r, deg = 90) { return this.#arc(r, deg, 1); }

  /** To a point in a smooth curve, arriving there in the given direction. */
  meet(x, y, heading, pull = 0.45) {
    const d = Math.hypot(x - this.x, y - this.y) * pull;
    this.#to([this.x + Math.cos(rad(this.h)) * d, this.y + Math.sin(rad(this.h)) * d, x - Math.cos(rad(heading)) * d, y - Math.sin(rad(heading)) * d, x, y]);
    this.h = heading;
    return this;
  }

  #arc(r, deg, side) {
    const parts = Math.ceil(deg / 45);
    const step = deg / parts;
    const k = (4 / 3) * Math.tan(rad(step) / 4) * r;
    for (let i = 0; i < parts; i++) {
      const [cx, cy] = [this.x + Math.cos(rad(this.h + side * 90)) * r, this.y + Math.sin(rad(this.h + side * 90)) * r];
      const h2 = this.h + side * step;
      const [x, y] = [cx - Math.cos(rad(h2 + side * 90)) * r, cy - Math.sin(rad(h2 + side * 90)) * r];
      this.#to([this.x + Math.cos(rad(this.h)) * k, this.y + Math.sin(rad(this.h)) * k, x - Math.cos(rad(h2)) * k, y - Math.sin(rad(h2)) * k, x, y]);
      this.h = h2;
    }
    return this;
  }

  #to(c) { this.curves.push(c); [this.x, this.y] = c.slice(4); return this; }

  /** Everything drawn so far, moved by a function that takes a point and gives a point. */
  map(f) {
    const p = new Pen(...f(...this.start), this.h);
    p.curves = this.curves.map((c) => [f(c[0], c[1]), f(c[2], c[3]), f(c[4], c[5])].flat());
    [p.x, p.y] = p.curves.length ? p.curves.at(-1).slice(4) : p.start;
    return p;
  }

  get d() { return `M${this.start.map(num).join(' ')}${this.curves.map((c) => `C${c.map(num).join(' ')}`).join('')}`; }

  /** The road as many short pieces: [x, y, length up to here]. */
  get line() {
    if (this.pieces?.of === this.curves.length) return this.pieces;
    const out = [[...this.start, 0]];
    let [x0, y0] = this.start;
    for (const [a, b, c, d, x, y] of this.curves) {
      const n = Math.max(2, Math.ceil(Math.hypot(x - x0, y - y0) / 3));
      for (let i = 1; i <= n; i++) {
        const t = i / n;
        const u = 1 - t;
        const p = [u * u * u * x0 + 3 * u * u * t * a + 3 * u * t * t * c + t * t * t * x, u * u * u * y0 + 3 * u * u * t * b + 3 * u * t * t * d + t * t * t * y];
        out.push([...p, out.at(-1)[2] + Math.hypot(p[0] - out.at(-1)[0], p[1] - out.at(-1)[1])]);
      }
      [x0, y0] = [x, y];
    }
    out.of = this.curves.length;
    this.pieces = out;
    return out;
  }

  get length() { return this.line.at(-1)[2]; }

  /** The point after a certain length. */
  after(s) {
    const l = this.line;
    const i = Math.max(1, l.findIndex((p) => p[2] >= s));
    const [a, b] = [l[i - 1], l[i]];
    const t = b[2] === a[2] ? 0 : Math.max(0, Math.min(1, (s - a[2]) / (b[2] - a[2])));
    return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
  }
}

export const num = (x) => String(Math.round(x * 10) / 10);

/**
 * The broken line in the middle of every road. Where two roads meet there is none, as on real ones.
 * @param {Pen[]} roads
 */
export function middle(roads, { dash = 15, gap = 12, clear = 20, ends = 0 } = {}) {
  const near = ([x, y], own) => roads.some((r) => r !== own && r.line.some(([a, b], i, l) => {
    if (!i) return false;
    const [c, d] = l[i - 1];
    const [dx, dy] = [a - c, b - d];
    const t = Math.max(0, Math.min(1, ((x - c) * dx + (y - d) * dy) / (dx * dx + dy * dy || 1)));
    return Math.hypot(x - c - t * dx, y - d - t * dy) < clear;
  }));
  let d = '';
  for (const r of roads) {
    const count = Math.max(1, Math.round((r.length - 2 * ends) / (dash + gap)));
    const step = (r.length - 2 * ends) / count;
    for (let i = 0; i < count; i++) {
      const s = ends + i * step + (step - dash) / 2;
      const p = [0, 0.25, 0.5, 0.75, 1].map((t) => r.after(s + t * dash));
      if (p.some((q) => near(q, r))) continue;
      d += `M${p.map((q) => q.map(num).join(' ')).join('L')}`;
    }
  }
  return d;
}

// ----------------------------------------------------------------- sheet

const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);

/** One picture. It keeps every letter once and points to it wherever it is used. */
export class Sheet {
  constructor(width, height, { title, ground, style = '' }) {
    Object.assign(this, { width, height, title, ground, style });
    this.parts = [];
    this.letters = new Map();
  }

  add(...svg) { this.parts.push(...svg); return this; }

  #letter(font, g) {
    const id = `${font.id}${g}`;
    if (!this.letters.has(id)) this.letters.set(id, font.path(g));
    return id;
  }

  /** @param {{font?: Font, size: number, fill: string, anchor?: number, spacing?: number}} o `anchor`: 0 begins at x, 0.5 is centred, 1 ends at x */
  text(text, x, y, { font = fonts.label, size, fill, anchor = 0, spacing = 0 }) {
    const l = font.set(text, spacing);
    const s = size / font.em;
    const uses = l.filter(({ g }) => font.path(g)).map(({ x: at, g }) => `<use href="#${this.#letter(font, g)}"${at ? ` x="${Math.round(at)}"` : ''}/>`).join('');
    return this.add(`<g fill="${fill}" transform="translate(${num(x - l.wide * s * anchor)} ${num(y)})scale(${Number(s.toFixed(5))})">${uses}</g>`);
  }

  /** Text that is painted on a road and follows it. `from` is where on the road it begins. */
  along(road, text, from, { font = fonts.code, size, fill, spacing = 0 }) {
    const l = font.set(text, spacing);
    const s = size / font.em;
    const parts = l.filter(({ g }) => font.path(g)).map(({ x, g }) => {
      const wide = font.advance(g) * s;
      const mid = from + x * s + wide / 2;
      const [[ax, ay], [bx, by], [cx, cy]] = [road.after(mid), road.after(mid - 4), road.after(mid + 4)];
      const turn = (Math.atan2(cy - by, cx - bx) * 180) / Math.PI;
      return `<use href="#${this.#letter(font, g)}" transform="translate(${num(ax)} ${num(ay)})rotate(${num(turn)})scale(${Number(s.toFixed(5))})translate(${Math.round(-font.advance(g) / 2)} ${Math.round(size * 0.34 / s)})"/>`;
    });
    this.add(`<g fill="${fill}">${parts.join('')}</g>`);
    return l.wide * s;
  }

  toString() {
    const { width: w, height: h } = this;
    const defs = [...this.letters].map(([id, d]) => `<path id="${id}" d="${d}"/>`).join('');
    return `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" role="img"><title>${esc(this.title)}</title>${this.style ? `<style>${this.style}</style>` : ''}<defs>${defs}</defs>${this.ground ? `<rect width="${w}" height="${h}" fill="${this.ground}"/>` : ''}${this.parts.join('')}</svg>\n`;
  }
}
