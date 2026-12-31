/**
 * Makes the pictures, the numbers in the texts and the PDF. All measured numbers are in numbers.json.
 *
 *   node docs/make.mjs         everything
 *   node docs/make.mjs img     only the pictures
 *   node docs/make.mjs text    only the texts: puts in the numbers, checks links and names
 *   node docs/make.mjs pdf     only the PDF
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { chrome } from './make/chrome.mjs';
import { heal, notes, parts, trust } from './make/diagrams.mjs';
import { book } from './make/pdf.mjs';
import { banner, how, numbers, social } from './make/pictures.mjs';
import { version } from './make/rust.mjs';
import { doubts, problems, refresh } from './make/texts.mjs';

const here = (p) => new URL(p, import.meta.url);
const n = JSON.parse(readFileSync(here('numbers.json'), 'utf8'));
const what = process.argv[2] ?? 'all';
if (!['all', 'img', 'text', 'pdf'].includes(what)) { console.error('Use: node docs/make.mjs [img | text | pdf]'); process.exit(2); }
const wants = (x) => what === 'all' || what === x;
const write = (p, data) => { writeFileSync(here(p), data); console.log(`docs/${p}`); };

let page;

try {
  if (wants('img')) {
    mkdirSync(here('img/'), { recursive: true });
    for (const [name, draw] of Object.entries({ banner, how, numbers, parts, heal, trust, notes })) for (const theme of ['light', 'dark']) write(`img/${name}-${theme}.svg`, String(draw(theme, n)));
    page ??= await chrome();
    await page.send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 640, deviceScaleFactor: 1, mobile: false });
    await page.show(`<body style="margin:0">${social(n)}`);
    write('img/social.png', Buffer.from((await page.send('Page.captureScreenshot', { format: 'png' })).data, 'base64'));
    await page.send('Emulation.clearDeviceMetricsOverride');
  }
  if (wants('text')) {
    for (const file of refresh(n)) console.log(`${file} has new numbers`);
    for (const x of doubts(n)) console.log(`READ AGAIN, this may no longer be true with the new numbers: ${x}`);
    const wrong = problems();
    if (wrong.length) throw new Error(wrong.join('\n'));
  }
  if (wants('pdf')) {
    page ??= await chrome();
    write('pacenote.pdf', await book(page, n, version));
  }
} catch (e) {
  console.error(e.message);
  process.exitCode = 1;
} finally { await page?.close(); }
