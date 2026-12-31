/** The docs as one book: cover, contents, chapters. Chrome sets the pages. */
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join } from 'node:path';
import { fonts, Sheet } from './draw.mjs';
import { bare, blocks, code, esc, inline } from './markdown.mjs';
import { lettering, THEMES } from './pictures.mjs';

const ROOT = new URL('../../', import.meta.url);
const read = (p) => readFileSync(new URL(p, ROOT), 'utf8');

/** The chapters: file, short name for the addresses inside the book, and the line at the foot of its pages. */
const CHAPTERS = [
  ['docs/architecture.md', 'how'],
  ['docs/decisions.md', 'why'],
  ['docs/api.md', 'use'],
  ['SECURITY.md', 'safe'],
];

/** Draws the flow charts. It is far too big for a dependency, so it is fetched once, always the same file. */
const MERMAID = { version: '13.0.0', sha256: 'b53f1c4cf2da9c6c17fc1f09c47e5468a53df95b946bf971de53fcd675e0400f' };
async function mermaid() {
  const dir = join(process.env.XDG_CACHE_HOME || join(homedir(), '.cache'), 'pacenote');
  const file = join(dir, `mermaid-${MERMAID.version}.js`);
  if (existsSync(file)) return readFileSync(file, 'utf8');
  const url = `https://registry.npmjs.org/mermaid/-/mermaid-${MERMAID.version}.tgz`;
  const res = await fetch(url).catch((e) => { throw new Error(`The flow charts need Mermaid once from ${url}, but: ${e.message}`); });
  if (!res.ok) throw new Error(`${url} answered ${res.status}`);
  const data = Buffer.from(await res.arrayBuffer());
  if (createHash('sha256').update(data).digest('hex') !== MERMAID.sha256) throw new Error(`${url} is not the file it should be`);
  const tmp = mkdtempSync(join(tmpdir(), 'pacenote-docs-'));
  try {
    writeFileSync(join(tmp, 'm.tgz'), data);
    execFileSync('tar', ['-xzf', join(tmp, 'm.tgz'), '-C', tmp, 'package/dist/mermaid.min.js']);
    mkdirSync(dir, { recursive: true });
    writeFileSync(`${file}.${process.pid}`, readFileSync(join(tmp, 'package/dist/mermaid.min.js')));
    renameSync(`${file}.${process.pid}`, file);
  } finally { rmSync(tmp, { recursive: true, force: true }); }
  return readFileSync(file, 'utf8');
}

const uri = (type, data) => `data:${type};base64,${Buffer.from(data).toString('base64')}`;
const FACES = [['Barlow', 400, 'Barlow-Regular'], ['Barlow', 600, 'Barlow-SemiBold'], ['Barlow Condensed', 600, 'BarlowCondensed-SemiBold'], ['Barlow Condensed', 700, 'BarlowCondensed-Bold'], ['Overpass Mono', 400, 'OverpassMono-Regular'], ['Overpass Mono', 600, 'OverpassMono-SemiBold']]
  .map(([family, weight, file]) => `@font-face{font-family:'${family}';font-weight:${weight};src:url(${uri('font/ttf', readFileSync(new URL(`fonts/${file}.ttf`, import.meta.url)))})}`).join('\n');

const { ink, soft, edge, ground, road, mark } = THEMES.light;
// Millimetres. The page itself has no margins at the sides, or Chrome would cut off the pictures and roads that run from edge to edge.
const [LEFT, RIGHT] = [36, 25];

const style = (titles) => `${FACES}
@page { size: A4; margin: 23mm 0 25mm }
@page plain { margin: 0 }
${titles.map(([id, title]) => `@page ${id} {
  @bottom-left { content: '${title.replace(/'/g, "\\'")}'; font: 600 10.5pt/6mm 'Barlow Condensed'; color: ${soft}; vertical-align: top; padding: 8mm 0 0 ${LEFT}mm; white-space: nowrap }
  @bottom-right { content: counter(page); font: 700 12pt/6mm 'Barlow Condensed'; color: ${ink}; text-align: center; background: ${mark}; border-radius: 1mm; width: 10mm; height: 6mm; margin: 8mm ${RIGHT}mm 11mm auto }
}
#${id} { page: ${id} }`).join('\n')}
* { box-sizing: border-box }
html { font: 400 9.9pt/14.7pt Barlow; color: ${ink}; font-kerning: normal; -webkit-print-color-adjust: exact; print-color-adjust: exact }
body, h1, h2, h3, h4, p, ul, ol, pre, table, figure { margin: 0; padding: 0 }
a { color: inherit; text-decoration: underline; text-decoration-thickness: .5pt; text-underline-offset: 1.8pt; text-decoration-color: ${soft} }
.cover, nav { page: plain; height: 297mm; overflow: hidden; position: relative }
.cover { background: ${THEMES.light.sign.ground} }
.cover svg { display: block; width: 210mm; height: 297mm }
nav, section { break-before: page }
section { padding: 0 ${RIGHT}mm 0 ${LEFT}mm }

nav { padding: 22mm 20mm 0 70mm }
nav .road { position: absolute; left: 22mm; top: 0; width: 11mm; height: 297mm; background: ${road} }
nav .road::after { content: ''; position: absolute; left: 5.05mm; top: 0; bottom: 0; width: .9mm; background: repeating-linear-gradient(${mark} 0 4mm, transparent 4mm 7.2mm) }
nav h1 { font: 700 34pt/36pt 'Barlow Condensed'; margin-bottom: 7mm }
nav h2 { font: 700 17pt/20pt 'Barlow Condensed'; margin: 6mm 0 1.4mm }
nav p, nav p + p { line-height: 14.2pt; margin: 0 }
nav a { text-decoration: none; display: block; position: relative }
nav a::before { content: attr(data-page); position: absolute; left: -20mm; width: 10mm; text-align: center; font: 600 11pt/14.2pt 'Barlow Condensed'; color: ${soft} }
nav h2 a::before { font: 700 13pt/6.4mm 'Barlow Condensed'; color: ${ink}; background: ${mark}; border-radius: 1mm; top: .3mm }

h1 { font: 700 40pt/41pt 'Barlow Condensed'; text-wrap: balance; max-width: 130mm }
.open { padding: 11mm 0 9mm }
.lane { height: 11mm; margin: 0 -${RIGHT}mm 9mm -${LEFT}mm; background: linear-gradient(${road} 5.05mm, transparent 5.05mm 5.95mm, ${road} 5.95mm), repeating-linear-gradient(90deg, ${mark} 0 4mm, ${road} 4mm 7.2mm) }
h2, h3, h4 { break-after: avoid; text-wrap: balance }
h2 { font: 700 21pt/23pt 'Barlow Condensed'; margin: 11mm 0 3mm }
h3 { font: 700 14.5pt/17pt 'Barlow Condensed'; margin: 7mm 0 2mm }
h4 { font: 600 11.5pt/15pt Barlow; margin: 5mm 0 1.5mm }
p, li { orphans: 3; widows: 3; text-wrap: pretty }
p:has(+ :is(ul, ol, pre, table)) { break-after: avoid }
p + p { margin-top: 2.6mm }
b { font-weight: 600 }
code { font: 400 .87em 'Overpass Mono'; font-variant-ligatures: none }
code span { white-space: nowrap }
code wbr { white-space: normal }
ul, ol { margin: 2.4mm 0 }
li { margin: 1.3mm 0 1.3mm 5.2mm; padding-left: 1mm }
ul > li { list-style-type: '–'; padding-left: 2mm; margin-left: 3.2mm }
ol > li::marker { font-weight: 600 }
ul + p, ol + p, pre + p, table + p, figure + p { margin-top: 3.2mm }
pre { font: 400 8.2pt/12.6pt 'Overpass Mono'; font-variant-ligatures: none; background: #edf1f3; padding: 3mm 4mm; border-radius: 1mm; break-inside: avoid; white-space: pre-wrap; margin: 3mm 0 }
pre span { display: block; padding-left: 4ch; text-indent: -4ch; overflow-wrap: anywhere }
pre i { font-style: normal; color: ${soft} }
table { width: 100%; border-collapse: collapse; margin: 3mm 0 4mm; font-size: 9.1pt; line-height: 12.8pt }
th { font: 600 10.5pt/13pt 'Barlow Condensed'; color: ${soft}; text-align: left; vertical-align: bottom; padding: 0 3.5mm 1.2mm 0; border-bottom: .9pt solid ${ink} }
td { vertical-align: top; padding: 1.4mm 3.5mm 1.4mm 0; border-bottom: .5pt solid ${edge} }
th:last-child, td:last-child { padding-right: 0 }
td.n, th.n { text-align: right; font-variant-numeric: tabular-nums }
tr { break-inside: avoid }
thead, tbody tr:first-child { break-after: avoid }
tbody tr:last-child:not(:first-child) { break-before: avoid }
td:first-child code { font-weight: 600 }
td.few { white-space: nowrap }
h2 code, h3 code, h4 code, th code { font: inherit }
figure { break-inside: avoid; margin: 5mm 0 }
figure.map { margin: 6mm -${RIGHT}mm 7mm -${LEFT}mm }
figure.map img { display: block; width: 210mm }
figure.chart { text-align: center }
figure.chart svg { max-width: 100%; max-height: 158mm; width: auto; height: auto }
figure.chart .edgeLabel rect { stroke: none }
`;

/** The road goes up the page, the way a navigator holds the map. */
function cover(n, version) {
  const c = THEMES.light.sign;
  const s = new Sheet(794, 1123, { ground: c.ground, title: 'Pacenote' });
  s.add('<g transform="translate(0 1123)rotate(-90)">');
  lettering(s, c, n, { x: 172, y: 322, size: 1.02, before: 190, after: 170, stop: 96 });
  s.add('</g>');
  const { head, label } = fonts;
  const x = 452;
  ['How', 'Pacenote', 'is built'].forEach((t, i) => s.text(t, x, 142 + i * 80, { font: head, size: 86, fill: c.ink }));
  ['Architecture, decisions,', 'functions and security'].forEach((t, i) => s.text(t, x, 372 + i * 36, { font: label, size: 30, fill: c.ink }));
  s.text('Dana Bestun', x, 1015, { font: label, size: 30, fill: c.ink });
  s.text(`Version ${version}`, x, 1053, { font: label, size: 30, fill: c.ink });
  return s;
}

const isNumber = (s) => /^[−+$]?[\d.,]+( %| ms| s| of \d+)?$|^(−|\+)?\d/.test(s);

/** One chapter as HTML. Links to other chapters lead there, links to other files of the repository are only words. */
function chapter([file, id], charts) {
  const list = blocks(read(file));
  const other = (to) => CHAPTERS.find(([f]) => f === (to.split('#')[0] ? new URL(to.split('#')[0], new URL(file, ROOT)).href.slice(ROOT.href.length) : file));
  const link = (to) => (/^https?:/.test(to) ? to : other(to) ? `#${[other(to)[1], ...to.split('#').slice(1)].join('-')}` : '');
  // In a book the other files are chapters, so they are called by their titles.
  const text = (t) => inline(t.replace(/\[[\w/]+\.md\]\(([^)]+)\)/g, (m, to) => (other(to) ? `["${bare(read(other(to)[0]).split('\n')[0].slice(2))}"](${to})` : m)), link);
  const [first, ...rest] = list;
  const html = rest.map((b) => {
    switch (b.kind) {
      case 'heading': return `<h${b.level} id="${id}-${b.id}">${text(b.text)}</h${b.level}>`;
      case 'text': return `<p>${text(b.text)}</p>`;
      case 'list': {
        if (b.items.every((x) => /^\[[^\]]+\]\(#[^)]+\)$/.test(x))) return ''; // a list of contents: the book has its own
        const t = b.numbers ? 'ol' : 'ul';
        return `<${t}>${b.items.map((x) => `<li>${text(x)}</li>`).join('')}</${t}>`;
      }
      case 'code': if (b.lang === 'mermaid') { charts.push(b.code); return `<figure class="chart" data-chart="${charts.length - 1}"></figure>`; } return code(b.code, b.lang);
      case 'picture': return `<figure class="map"><img alt="${esc(b.alt)}" src="${uri('image/svg+xml', readFileSync(new URL(b.src, new URL(file, ROOT))))}"></figure>`;
      default: {
        const right = b.head.map((_, i) => i > 0 && b.rows.every((r) => !r[i] || isNumber(bare(r[i]))));
        const row = (tag, cells) => `<tr>${cells.map((c, i) => `<${tag} class="${right[i] ? 'n' : bare(c).length < 13 ? 'few' : ''}">${text(c)}</${tag}>`).join('')}</tr>`;
        return `<table>${b.head.some(Boolean) ? `<thead>${row('th', b.head)}</thead>` : ''}<tbody>${b.rows.map((r) => row('td', r)).join('')}</tbody></table>`;
      }
    }
  }).join('\n');
  return { id, title: bare(first.text), sections: rest.filter((b) => b.kind === 'heading' && b.level === 2).map((b) => [`${id}-${b.id}`, bare(b.text)]), html: `<section id="${id}"><div class="open"><h1>${text(first.text)}</h1></div><div class="lane"></div>\n${html}</section>` };
}

/** @returns {Promise<{pdf: Buffer, html: string}>} */
export async function book(page, show, n, version) {
  const charts = [];
  const all = CHAPTERS.map((c) => chapter(c, charts));
  const contents = `<nav><div class="road"></div><h1>Contents</h1>${all.map((c) => `<h2><a href="#${c.id}">${esc(c.title)}</a></h2>${c.sections.map(([to, t]) => `<p><a href="#${to}">${esc(t)}</a></p>`).join('')}`).join('')}</nav>`;
  await show(`<!doctype html><html lang="en"><head><meta charset="utf-8"><title>How Pacenote is built</title><style>${style(all.map((c) => [c.id, c.title]))}</style></head><body><div class="cover">${cover(n, version)}</div>${contents}${all.map((c) => c.html).join('')}</body></html>`);
  await page.eval(async () => { await Promise.all([...document.fonts].map((f) => f.load())); await Promise.all([...document.images].map((i) => i.decode())); });
  await page.eval(await mermaid());
  const bad = await page.eval(async (list, c) => {
    const m = window.mermaid;
    m.initialize({ startOnLoad: false, securityLevel: 'strict', theme: 'base', fontFamily: 'Barlow', flowchart: { useMaxWidth: false, nodeSpacing: 30, rankSpacing: 30, padding: 8, curve: 'basis', wrappingWidth: 260 }, sequence: { useMaxWidth: false, mirrorActors: false, messageFontFamily: 'Barlow', actorFontFamily: 'Barlow', noteFontFamily: 'Barlow', messageFontSize: 15, actorFontSize: 16, noteFontSize: 15 },
      themeVariables: { fontFamily: 'Barlow', fontSize: '15px', primaryColor: '#f7f9fa', primaryTextColor: c.ink, primaryBorderColor: c.ink, lineColor: c.ink, secondaryColor: '#fff', tertiaryColor: '#fff', edgeLabelBackground: '#fff', actorBkg: c.mark, actorBorder: c.ink, actorTextColor: c.ink, signalColor: c.ink, signalTextColor: c.ink, noteBkgColor: '#edf1f3', noteBorderColor: '#edf1f3', noteTextColor: c.ink } });
    const wrong = [];
    for (const [i, code] of list.entries()) {
      try { await m.parse(code); document.querySelector(`[data-chart="${i}"]`).innerHTML = (await m.render(`chart${i}`, code)).svg; } catch (e) { wrong.push(`chart ${i + 1}: ${e.message}`); }
    }
    return wrong;
  }, charts, { ink, mark });
  if (bad.length) throw new Error(`Mermaid does not understand this:\n${bad.join('\n')}`);
  const print = async (more) => Buffer.from((await page.send('Page.printToPDF', { printBackground: true, preferCSSPageSize: true, ...more }, 60000)).data, 'base64');
  // Chrome cannot write "see page 12" by itself (CSS target-counter). So it prints twice: the first time tells the pages.
  const pages = pagesOf(await print());
  await page.eval((all) => { for (const a of document.querySelectorAll('nav a')) a.dataset.page = all[a.hash.slice(1)] || ''; }, Object.fromEntries(pages));
  const pdf = await print({ generateTaggedPDF: true, generateDocumentOutline: true });
  const lost = all.flatMap((c) => [c.id, ...c.sections.map(([id]) => id)]).filter((id) => !pages.get(id) || pagesOf(pdf).get(id) !== pages.get(id));
  if (lost.length) throw new Error(`The contents have no right page number for: ${lost.join(', ')}`);
  return { pdf, html: await page.eval(() => document.documentElement.outerHTML) };
}

/** On which page of a PDF from Chrome each place stands that a link leads to. */
function pagesOf(pdf) {
  const text = pdf.toString('latin1');
  const groups = new Map([...text.matchAll(/(\d+) 0 obj\s*<<\/Type \/Pages\b([^>]*)/g)].map((m) => [m[1], m[2]]));
  const under = (id) => (groups.has(id) ? groups.get(id).match(/\/Kids \[([^\]]*)/)[1].match(/\d+(?= 0 R)/g).flatMap(under) : [id]);
  const order = under([...groups].find(([, g]) => !g.includes('/Parent'))[0]);
  return new Map([...text.matchAll(/\/([\w-]+) \[(\d+) 0 R \/XYZ/g)].map((m) => [m[1], order.indexOf(m[2]) + 1]));
}
