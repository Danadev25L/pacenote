/**
 * Makes the pictures, the numbers in the texts and the PDF. All measured numbers are in numbers.json.
 *
 *   node docs/make.mjs         everything
 *   node docs/make.mjs img     only the pictures
 *   node docs/make.mjs text    only the texts: puts in the numbers, checks links and names
 *   node docs/make.mjs pdf     only the PDF
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { Browser } from '../src/engine.js';
import { heal, notes, parts, trust } from './make/diagrams.mjs';
import { book } from './make/pdf.mjs';
import { banner, how, numbers, social } from './make/pictures.mjs';
import { doubts, problems, refresh } from './make/texts.mjs';

const here = (p) => new URL(p, import.meta.url);
const read = (p) => JSON.parse(readFileSync(here(p), 'utf8'));
const n = read('numbers.json');
const what = process.argv[2] ?? 'all';
if (!['all', 'img', 'text', 'pdf'].includes(what)) { console.error('Use: node docs/make.mjs [img | text | pdf]'); process.exit(2); }
const wants = (x) => what === 'all' || what === x;
const write = (p, data) => { writeFileSync(here(p), data); console.log(`docs/${p}`); };

let browser;
/** A page of Chrome, for what only a browser can do. */
async function blank() {
  browser ??= await Browser.launch({ browser: 'chrome' });
  const page = await browser.newPage();
  const { frameTree } = await page.send('Page.getFrameTree');
  return { page, show: (html) => page.send('Page.setDocumentContent', { frameId: frameTree.frame.id, html }) };
}

try {
  if (wants('img')) {
    mkdirSync(here('img/'), { recursive: true });
    for (const [name, draw] of Object.entries({ banner, how, numbers, parts, heal, trust, notes })) for (const theme of ['light', 'dark']) write(`img/${name}-${theme}.svg`, String(draw(theme, n)));
    const { page, show } = await blank();
    await page.send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 640, deviceScaleFactor: 1, mobile: false });
    await show(`<body style="margin:0">${social(n)}`);
    write('img/social.png', await page.screenshot());
  }
  if (wants('text')) {
    for (const file of refresh(n)) console.log(`${file} has new numbers`);
    for (const x of doubts(n)) console.log(`READ AGAIN, this may no longer be true with the new numbers: ${x}`);
    const wrong = problems();
    if (wrong.length) throw new Error(wrong.join('\n'));
  }
  if (wants('pdf')) {
    const { page, show } = await blank();
    write('pacenote.pdf', (await book(page, show, n, read('../package.json').version)).pdf);
  }
} catch (e) {
  console.error(e.message);
  process.exitCode = 1;
} finally { await browser?.close(); }
