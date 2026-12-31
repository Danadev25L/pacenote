/**
 * From a text the AI quoted to the thing on the page it means.
 * Works on the page as it was read, so it finds exactly what the AI saw.
 */
import { keys } from './words.js';

const plain = (s) => String(s || '').toLowerCase().replace(/^image: /, '').replace(/[“”"'‘’`]/g, '').replace(/…$/, '').replace(/\s+/g, ' ').trim();

/**
 * @param {{nodes: object[]}} snap
 * @param {string} text
 * @param {{chance?: Map<number, number>, role?: string}} [o]
 * @returns {{i: number, n: object, twins: number} | null}
 */
export function seek(snap, text, { chance, role } = {}) {
  const want = plain(text);
  if (!want) return null;
  const wantKeys = keys(want);
  let best = null;
  let twins = 0;
  snap.nodes.forEach((n) => {
    if (!n.i || n.k === 'box') return;
    let s = 0;
    // What stands in a field is a weaker sign than what something is called.
    for (const [have, weight] of [[plain(n.k === 'text' ? n.t : n.n), 1], [plain(n.v), 0.6], [plain(n.ph), 1], [plain(n.guess), 1], [plain((n.o || []).includes(text) ? text : ''), 1]]) {
      if (!have) continue;
      let t = 0;
      if (have === want) t = 100;
      else if (have.startsWith(want)) t = 80 - Math.min(20, (have.length - want.length) / 10);
      else if (want.startsWith(have) && have.length > 3) t = 70 - Math.min(30, (want.length - have.length) / 4);
      else if (want.length > 2 && have.includes(want)) t = 60 - Math.min(20, (have.length - want.length) / 20);
      else if (wantKeys.length > 1) { const h = new Set(keys(have)); const part = wantKeys.filter((w) => h.has(w)).length / wantKeys.length; if (part > 0.7) t = 45 * part - Math.min(15, h.size / 5); }
      s = Math.max(s, t * weight);
    }
    if (s < 25) return;
    if (n.k === 'control') s += 6;
    if (role && n.r === role) s += 8;
    if (n.off || (n.s || []).includes('disabled')) s -= 12;
    if (best && Math.abs(best.s - s) < 0.5) twins++; else if (!best || s > best.s) twins = 0;
    const c = chance?.get(n.i) || 0;
    if (!best || s > best.s + 0.5 || (Math.abs(best.s - s) <= 0.5 && c > best.c)) best = { i: n.i, n, s, c };
  });
  return best && { i: best.i, n: best.n, twins };
}
