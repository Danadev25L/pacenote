/** Saved sign-ins. A person signs in once by hand; after that Pacenote can start signed in. */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { family, host, isPrivate } from './guard.js';
import { home, place } from './trail.js';

const whole = (url) => (/^[a-z][a-z0-9+.-]*:\/\//i.test(url) ? url : `https://${url}`);
/** One sign-in for all of example.com, whatever comes in front of it. */
export const siteOf = (url) => { const h = host(whole(url)); return !h || isPrivate(h) ? place(whole(url)) : family(h); };
const file = (url) => join(home(), 'logins', `${siteOf(url).replace(/[^\w.-]/g, '_')}.json`);

/** @returns {object | undefined} the saved state for this address */
export function loadLogin(url) { if (!url) return undefined; try { return JSON.parse(readFileSync(file(url), 'utf8')); } catch { return undefined; } }

/** Keeps the cookies of this site only, not those of everything that was open on the way. */
export function saveLogin(url, state) {
  const site = siteOf(url).split(':')[0];
  const cookies = (state.cookies || []).filter((c) => { const d = String(c.domain || '').replace(/^\./, ''); return d === site || d.endsWith(`.${site}`); });
  mkdirSync(join(home(), 'logins'), { recursive: true, mode: 0o700 });
  writeFileSync(file(url), JSON.stringify({ ...state, cookies }), { mode: 0o600 });
  return { file: file(url), cookies: cookies.length };
}
