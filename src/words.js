/**
 * Words: cutting text into comparable pieces, and knowing which words mean the
 * same thing on a website ("basket" and "cart", "adults" and "passengers").
 */

const STOP = new Set(('a an and are as at be by can do for from get go has have how i if in into is it its just let me my of on or our please so some that the their them then there these they this to up us was we were what when which who will with you your find '
  + 'show want need make use using via within without only also any all each one two than').split(' '));

/** Groups of words that point at the same kind of control. The first word is the name of the group. */
const GROUPS = `
login signin sign-in log-in logon
signup register sign-up join enroll create-account
logout signout log-out sign-out
cart basket bag trolley
checkout pay payment purchase buy order
search find lookup explore browse
delete remove trash discard erase clear
settings preferences options configure customize
next continue proceed forward following
previous back prior earlier
submit send apply save confirm ok done update post
filter refine narrow facet
sort order-by arrange ranking
price cost fare rate budget amount $ usd dollar money
people passenger guest adult traveler traveller occupancy party person child children infant senior rider seat ticket
from origin departure depart leaving pickup start
to destination arrival arrive going dropoff return
date calendar day month checkin checkout-date when year week weekend today tomorrow january february march april may june july august september october november december jan feb mar apr jun jul aug sep sept oct nov dec monday tuesday wednesday thursday friday saturday sunday
time hour am pm morning afternoon evening noon night
location city place address zip zipcode postal where near nearby state country region area town store
menu navigation hamburger
more expand all view-all see-all details
close dismiss cancel x
size dimension small medium large xl xxl fit
color colour black white red blue green grey gray pink brown navy
quantity qty count number how-many
review rating star feedback score opinion
add new create plus compose insert
edit change modify rename adjust
reservation booking book reserve table
trip itinerary travel vacation holiday tour cruise
flight airline plane airport nonstop economy cabin
car vehicle rental rent suv truck van sedan
hotel stay room lodging accommodation hostel motel property
restaurant dining food dinner lunch brunch cuisine eat
movie film cinema theater theatre showtime
show series tv episode season watch stream
music song album artist track playlist band concert
game match fixture schedule tournament league
team club roster squad player
score result standings stats statistics table-standings
news article story headline blog
help support faq contact
account profile
language locale translate
phone mobile tel cell telephone
email mail e-mail
women woman ladies female womens
men man male mens
kid boy girl youth toddler baby kids
cheap low lowest sale discount deal clearance offer promo coupon
best top popular trending recommended featured
gift giftcard card voucher
job career hiring position
train rail bus subway metro transit
parking garage park
shipping delivery pickup-option
favorite wishlist like heart saved
share repost
comment reply discussion
download export
upload attach attachment file import
open show unlock reveal
hide collapse less
play start-video listen
home homepage main start-page
category department type genre kind section topic
brand maker manufacturer label
condition used new-condition refurbished
subscribe newsletter follow
status track tracking
policy terms privacy
`;

/** Word endings that rarely change what a word is about. */
export function stem(w) {
  if (w.length < 4 || /\d/.test(w)) return w;
  if (w.endsWith('ies') && w.length > 4) return w.slice(0, -3) + 'y';
  if (w.endsWith('est') && w.length > 5) { const b = w.slice(0, -3); return /i$/.test(b) ? `${b.slice(0, -1)}y` : b; }
  if (/(ss|us|is)$/.test(w)) return w;
  if (/(ch|sh|x|z|ss)es$/.test(w)) return w.slice(0, -2);
  if (w.endsWith('s')) w = w.slice(0, -1);
  if (w.length > 5 && w.endsWith('ing')) { const b = w.slice(0, -3); return /(.)\1$/.test(b) && !/(ll|ss)$/.test(b) ? b.slice(0, -1) : b; }
  if (w.length > 4 && w.endsWith('ed')) { const b = w.slice(0, -2); return /(.)\1$/.test(b) && !/(ll|ss)$/.test(b) ? b.slice(0, -1) : b; }
  return w;
}

const GROUP = new Map();
for (const line of GROUPS.trim().split('\n')) {
  const all = line.trim().split(/\s+/);
  for (const w of all) { const k = stem(w.replace(/-/g, '')); if (!GROUP.has(k)) GROUP.set(k, []); GROUP.get(k).push(all[0]); }
}
/** Which groups of meaning a word belongs to. */
export const groups = (w) => GROUP.get(w) || [];

const PAIRS = /\b(sign|log|check|drop|pick|opt)[\s-]+(in|out|up|off|on)\b/g;

/**
 * Splits text into plain lower-case words. Names stay whole however they are written (GitHub, iPhone, 16GB, e-book),
 * names from program code do not: "addToCart-btn" becomes add, to, cart, btn. With `code`, everything is split.
 */
export function words(text, code = false) {
  const s = String(text ?? '').normalize('NFD').replace(/\p{M}+/gu, '')
    .replace(code ? /[A-Za-z\d]+/g : /(?<![A-Za-z\d])[a-z]{2,}[A-Z][A-Za-z\d]*/g, (w) => w.replace(/([a-z\d])([A-Z])/g, '$1 $2'))
    .toLowerCase().replace(PAIRS, '$1$2').replace(/(?<![\p{L}\p{N}])([a-z]|wi)-(?=[a-z]{2})/gu, '$1').replace(/['’]/g, '');
  const out = [];
  for (const m of s.matchAll(/[\p{L}\p{N}$€£¥]+/gu)) {
    const w = m[0];
    // Languages written without spaces are cut into pairs of letters.
    if (/[\u3040-\u30ff\u3400-\u9fff\uac00-\ud7af]/.test(w) && w.length > 1) for (let i = 0; i < w.length - 1; i++) out.push(w.slice(i, i + 2)); else out.push(w);
  }
  return out;
}

/** The words that carry meaning, shortened to their stem. */
export const keys = (text, code) => words(text, code).filter((w) => !STOP.has(w)).map(stem);

/** How alike two words are, 0 to 1, forgiving one or two typing mistakes. */
export function close(a, b) {
  if (a === b) return 1;
  const [s, l] = a.length < b.length ? [a, b] : [b, a];
  if (s.length < 3 || /\d/.test(s + l)) return 0;
  if (l.startsWith(s)) return s.length >= 4 || l.length - s.length <= 2 ? 0.6 + 0.35 * (s.length / l.length) : 0;
  if (s.length < 5 || l.length - s.length > 2) return 0;
  const max = s.length >= 8 ? 2 : 1;
  let row = Array.from({ length: s.length + 1 }, (_, i) => i);
  for (let j = 1; j <= l.length; j++) {
    const next = [j];
    let low = j;
    for (let i = 1; i <= s.length; i++) { next[i] = Math.min(row[i] + 1, next[i - 1] + 1, row[i - 1] + (s[i - 1] === l[j - 1] ? 0 : 1)); low = Math.min(low, next[i]); }
    if (low > max) return 0;
    row = next;
  }
  return row[s.length] <= max ? 0.85 - 0.15 * (row[s.length] - 1) : 0;
}

/**
 * About how many tokens a text costs an AI. The numbers were fitted to what Claude really
 * counted for 33 pages (within about 10%). Used to plan with, never reported as a result.
 */
export function tokens(text) {
  let n = 0;
  for (const m of String(text).matchAll(/[a-z]+|[A-Z][a-z]+|[A-Z]+|\d+|\s*\n+\s*|[!-~]|[^\s!-~]/g)) {
    const { length } = m[0];
    const c = m[0].charCodeAt(0);
    if ((c >= 97 && c <= 122) || (c >= 65 && c <= 90)) n += length <= 3 ? 2.1 : length <= 5 ? 1.25 : length <= 8 ? 1.7 : length * 0.53;
    else if (c >= 48 && c <= 57) n += 1.25 * Math.ceil(length / 3);
    else if (c <= 32) n += 1.8;
    else n += c < 127 ? 1.05 : 1.6;
  }
  return Math.ceil(n);
}
