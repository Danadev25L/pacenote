/** Pacenote's notes inside a program that already has a browser: Playwright, Puppeteer, or anything with `evaluate`. */
import { pageScript } from './inpage.js';
import { notes } from './notes.js';

/**
 * Reads a page that somebody else controls and writes the notes for it.
 * @param {{evaluate: (script: string) => Promise<any>}} page a page of Playwright or Puppeteer
 * @param {{goal?: string, look?: string, budget?: number, history?: object[], known?: Record<string, number>}} [ask]
 * @returns {Promise<{text: string, whole: boolean, tokens: number, controls: number, left: string, shown: number[], snap: object}>}
 */
export async function notesFor(page, ask = {}) {
  await page.evaluate(`window.__pacenote || (${pageScript})()`);
  const snap = JSON.parse(await page.evaluate('JSON.stringify(window.__pacenote.index())'));
  const { text, whole, tokens, controls, left, shown } = notes(snap, ask);
  return { text, whole, tokens, controls, left, shown, snap };
}

/**
 * The element behind a number in the notes, as a handle of that program: `(await elementAt(page, 12)).click()`.
 * @param {{evaluateHandle: (script: string) => Promise<any>}} page
 * @param {number} i
 */
export async function elementAt(page, i) { return (await page.evaluateHandle(`window.__pacenote.elementOf(${Number(i)})`)).asElement(); }
