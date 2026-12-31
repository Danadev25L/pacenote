/** The diagrams of the engineering docs, in the same look as the pictures of the README. */
import { fonts, num, Pen, Sheet } from './draw.mjs';
import { car, count, dashes, finish, THEMES } from './pictures.mjs';
import { ranking } from './ranking.mjs';

const { head, mono, code, body } = fonts;

const colors = (theme) => ({ ...THEMES[theme], stop: '#d3341f' });
const lines = (s, list, x, y, step, o) => list.forEach((t, i) => s.text(t, x, y + i * step, o));

/** A title with the names of its files, and what it does. */
function part(s, c, x, y, title, files, text, size = 34) {
  s.text(title, x, y, { font: head, size, fill: c.ink });
  if (files) s.text(files, x + head.width(title, size) + 12, y, { font: mono, size: 16.5, fill: c.soft });
  lines(s, text, x, y + 29, 25, { font: body, size: 19.5, fill: c.ink });
}

/** Words on a road, with the broken line on both sides of them. `spots` are [where on the road, text], or [from, '', how long] for a junction. */
function painted(s, road, spots, c, { size = 19, from = 6, to = road.length - 6 } = {}) {
  let l = from;
  for (const [at, text, long] of spots) {
    dashes(s, road, l, at - 12, c);
    l = at + (long || s.along(road, text, at, { font: code, size, fill: c.paint }) + 14);
  }
  dashes(s, road, l, to, c);
}

/** The AI stands on a yellow card, wherever it is asked. The seam keeps it apart from a yellow road. */
function ai(s, c, x, y, wide, files, text) {
  const tall = (files ? 24 : 0) + 58 + text.length * 21;
  s.add(`<rect x="${x}" y="${y}" width="${wide}" height="${tall}" rx="6" fill="${c.mark}" stroke="${c.ground}" stroke-width="8" paint-order="stroke"/>`);
  s.text('AI', x + 18, y + 41, { font: head, size: 38, fill: c.onMark });
  if (files) s.text(files, x + 18, y + 65, { font: mono, size: 15.5, fill: '#4d4410' });
  lines(s, text, x + 18, y + (files ? 90 : 66), 21, { font: body, size: 18, fill: c.onMark });
}

/** A striped bar across a road. */
function barrier(s, x, y, wide, tall, c) {
  const id = `bar${Math.round(x)}`;
  let d = '';
  for (let b = -wide; b < tall; b += wide * 1.3) d += `M${num(x)} ${num(y + b + wide * 0.65)}l${wide} ${num(-wide * 0.65)}v${num(wide * 0.65)}l${-wide} ${num(wide * 0.65)}z`;
  s.add(`<clipPath id="${id}"><rect x="${num(x)}" y="${num(y)}" width="${wide}" height="${tall}" rx="4"/></clipPath><rect x="${num(x)}" y="${num(y)}" width="${wide}" height="${tall}" rx="4" fill="#fff" stroke="${c.ground}" stroke-width="10" paint-order="stroke"/><path d="${d}" fill="${c.stop}" clip-path="url(#${id})"/>`);
}

/** One step of the agent is one lap. The known way is the short cut that leaves the AI out. */
export function parts(theme) {
  const c = colors(theme);
  const [W, H, WIDE] = [1280, 706, 42];
  const s = new Sheet(W, H, { ground: c.ground, title: 'One step is one lap: the page, the reader, the guard, the notes, the AI, the commands, the guard again, the hands, and back to the page. On the known way a step leaves out the notes, the AI and the commands, but not the guard.' });
  const [left, right, top, low, r] = [69, 1148, 252, 508, 88];
  const lap = new Pen(left + r, top, 0).go(right - left - 2 * r).right(r).go(low - top - 2 * r).right(r).go(right - left - 2 * r).right(r).go(low - top - 2 * r).right(r);
  const cut = new Pen(800, top, 0).go(10).right(62).go(low - top - 124).right(62).go(10);
  s.add(`<path d="${lap.d}Z${cut.d}" fill="none" stroke="${c.road}" stroke-width="${WIDE}"/>`);

  s.text('Only the AI on the right is somewhere else. Everything else runs on your computer.', 48, 62, { size: 30, fill: c.soft });

  const above = top - 116;
  part(s, c, 96, above, 'Page', 'engine.js', ['Lightpanda or Chrome', 'opens it and waits', 'until it is calm.']);
  part(s, c, 318, above, 'Reader', 'inpage.js', ['Runs inside the page.', 'Lists all controls and texts', 'and gives them numbers.']);
  part(s, c, 606, above, 'Guard', 'guard.js', ['Takes secrets out.', 'Marks text that tries', 'to give orders.']);
  part(s, c, 926, above, 'Notes', 'rank.js, notes.js', ['A small model picks what', 'matters for the task.', 'About 1,000 tokens.']);
  const below = low + 64;
  part(s, c, 926, below, 'Commands', 'say.js', ['One short line each,', 'such as: click 4']);
  part(s, c, 574, below, 'Guard', 'guard.js', ['Is this allowed? Paying,', 'deleting, sending and', 'uploads need your yes.']);
  part(s, c, 262, below, 'Hands', 'act.js, seek.js', ['Press and type as a person', 'would, and find out what', 'really happened.']);

  // The AI is the only part that is somewhere else, so it gets the marker.
  ai(s, c, 1026, 318, 206, 'ai.js, prompt.js', ['Reads the notes and', 'says what to do next.']);

  // What travels on the road is painted on it. The lower half runs to the left, but is written to the right.
  const x0 = left + r;
  const long = right - left - 2 * r;
  const back = new Pen(x0, low, 0).go(long);
  const bend = (Math.PI * r) / 2;
  painted(s, lap, [[430 - x0, 'all of the page'], [822 - x0, '', 78], [928 - x0, 'the notes']], c, { to: long + 112 });
  painted(s, back, [[164 - x0, 'a real click'], [458 - x0, 'allowed'], [822 - x0, '', 78], [930 - x0, 'click 4']], c, { from: 0, to: long });
  dashes(s, lap, long + bend + low - top - 2 * r + 34, long + 2 * bend + low - top - 2 * r + 10, c);
  dashes(s, lap, 2 * (long + bend) + low - top - 2 * r + 10, lap.length - 4, c);
  dashes(s, cut, 36, cut.length - 36, c);
  const [cx, cy] = cut.after(cut.length / 2);
  s.add(`<path d="M${num(cx)} ${num(cy - 36)}v72" stroke="${c.road}" stroke-width="9"/><g transform="translate(${num(cx)} ${num(cy)})rotate(90)scale(1.1)">${car()}</g>`);

  part(s, c, 126, 340, 'One visit', 'session.js', ['Drives the laps and writes down', 'what was done, for the memory', 'and for the replay.']);
  part(s, c, 450, 340, 'The known way', 'trail.js, place.js', ['The second time the steps come from', 'the memory, and no AI is asked. The', 'guard looks at them all the same.']);
  return s;
}

/** The case is a test of the project: `heals a route when the website has changed` in test/agent.test.mjs. */
export function heal(theme) {
  const c = colors(theme);
  const [W, H, WIDE] = [1280, 676, 42];
  const s = new Sheet(W, H, { ground: c.ground, title: 'When the website has changed. A known way presses "Add to cart". One day the button is called "Into the basket". The AI is asked for this one step, and from then on the way has the new step.' });
  s.text('Only the step that no longer works goes to the AI.', 48, 62, { size: 30, fill: c.soft });
  const [y1, y2, y3] = [178, 340, 612];
  const straight = (y) => new Pen(-20, y, 0).go(W + 40);
  const at = (x) => x + 20;
  const roads = [y1, y2, y3].map(straight);
  // Around the closed part: down to the AI and up again.
  const round = new Pen(300, y2, 0).go(10).meet(470, y2 + 112, 0, 0.5).go(500).meet(1130, y2, 0, 0.5).go(10);
  s.add(`<path d="${[...roads, round].map((r) => r.d).join('')}" fill="none" stroke="${c.road}" stroke-width="${WIDE}"/>`);

  const row = (y, task, text) => {
    s.text(task, 48, y - 38, { font: head, size: 34, fill: c.ink });
    s.text(text, 48 + head.width(task, 34) + 16, y - 38, { size: 28, fill: c.soft });
  };
  row(y1, 'Put black tea in the cart', 'The AI has found the way, and it is remembered.');
  row(y2, 'Put tea pot in the cart', 'The button has a new name, so this part of the way is closed.');
  row(y3, 'Put green tea in the cart', 'The way has the new step. The AI is not asked at all.');

  const was = 'click "Add to cart"';
  const is = 'click "Into the basket"';
  painted(s, roads[0], [[at(120), 'open /room'], [at(650), was]], c, { to: at(1184) });
  painted(s, roads[1], [[at(120), 'open /room'], [at(310), '', 90], [at(610), was], [at(1050), '', 90]], c, { to: at(1184) });
  painted(s, roads[2], [[at(120), 'open /room'], [at(626), is]], c, { to: at(1184) });
  painted(s, round, [[round.length - 460, is]], c, { from: 44, to: round.length - 134 });
  // Whoever drives today does not get through here.
  s.add(`<path d="M458 ${y2}H982" stroke="${c.ground}" stroke-width="${WIDE + 2}" stroke-opacity=".62"/>`);
  barrier(s, 458, y2 - 31, 20, 62, c);
  barrier(s, 962, y2 - 31, 20, 62, c);
  ai(s, c, 474, y2 + 70, 206, '', ['This one step only.']);
  for (const y of [y1, y2, y3]) s.add(finish(1192, y, WIDE, c.finish));
  const l = round.length - 96;
  const [[ax, ay], [bx, by], [px, py]] = [round.after(l - 3), round.after(l + 3), round.after(l)];
  s.add(`<path d="M${[-38, -19, 0, 19, 38].map((v) => round.after(l + v).map(num).join(' ')).join('L')}" fill="none" stroke="${c.road}" stroke-width="9"/><g transform="translate(${num(px)} ${num(py)})rotate(${num((Math.atan2(by - ay, bx - ax) * 180) / Math.PI)})scale(1.1)">${car()}</g>`);
  return s;
}

/** The same lap as a map with borders: what each side gets to see. */
export function trust(theme) {
  const c = colors(theme);
  const [W, H, WIDE] = [1280, 726, 42];
  const s = new Sheet(W, H, { ground: c.ground, title: 'Who sees what. The page goes from the website to your computer. The guard takes secrets out, and only the notes go on to the AI. The AI answers with a command that holds the placeholder {{password}}. The guard asks whether it is allowed and puts the real password in, only on its own website.' });
  const [west, east] = [384, 916]; // the borders
  s.add(`<rect x="${west}" y="88" width="${east - west}" height="${H - 88}" fill="${c.pad}"/>`);
  s.text('The same lap, now as a map with borders. The guard stands inside of your computer.', 48, 62, { size: 30, fill: c.soft });
  const [left, right, top, low] = [90, 1190, 218, 374];
  const r = (low - top) / 2;
  const long = right - left - 2 * r;
  const lap = new Pen(left + r, top, 0).go(long).right(r, 180).go(long).right(r, 180);
  s.add(`<path d="${lap.d}Z" fill="none" stroke="${c.road}" stroke-width="${WIDE}"/>`);
  const x0 = left + r;
  const at = (x) => x - x0;
  const back = new Pen(x0, low, 0).go(long);
  // Painted across each border is what crosses it.
  const over = (x, text) => [at(x - code.width(text, 19) / 2), text];
  painted(s, lap, [over(west, 'the page'), over(east, 'the notes')], c, { to: long + Math.PI * r });
  painted(s, back, [over(west, 'type 5 the real password'), over(east, 'type 5 {{password}}')], c, { from: 0, to: long });
  dashes(s, lap, 2 * long + Math.PI * r + 8, lap.length - 6, c);

  const title = (x, text, soft) => { s.text(text, x, 142, { font: head, size: 38, fill: c.ink }); if (soft) s.text(soft, x + head.width(text, 38) + 14, 142, { size: 25, fill: c.soft }); };
  title(48, 'The website', 'may lie');
  title(west + 32, 'Your computer', 'Pacenote and the browser');
  title(east + 32, 'The AI', 'reads and answers');

  // One guard for both directions.
  const post = 640;
  s.add(`<rect x="${post - 58}" y="${top - 34}" width="116" height="${low - top + 68}" rx="6" fill="${c.mark}" stroke="${c.pad}" stroke-width="8" paint-order="stroke"/>`);
  s.text('Guard', post, (top + low) / 2 + 4, { font: head, size: 34, fill: c.onMark, anchor: 0.5 });
  s.text('guard.js', post, (top + low) / 2 + 26, { font: mono, size: 15.5, fill: '#4d4410', anchor: 0.5 });
  s.text('secrets out', post, top + 6, { font: body, size: 18, fill: c.onMark, anchor: 0.5 });
  s.text('allowed?', post, low + 6, { font: body, size: 18, fill: c.onMark, anchor: 0.5 });

  const list = (x, y, name, text) => { s.text(name, x, y, { size: 27, fill: c.ink }); lines(s, text, x, y + 28, 24, { font: body, size: 18.5, fill: c.ink }); };
  list(48, 468, 'Gets', ['Clicks and typed text. A file if', 'the task names it or you say yes.', 'A password only if it belongs', 'to this website.']);
  list(48, 624, 'Does not get', ['The memory, and the sign-ins', 'of other websites.']);
  list(west + 32, 468, 'Keeps', ['Ways and sign-ins in ~/.pacenote, in files', 'that only you can read.']);
  list(west + 32, 576, 'Does not keep', ['Passwords. You give them in environment', 'variables, and they are never written down.', 'Ways and replays hold {{password}} instead.']);
  list(east + 32, 468, 'Gets', ['The task, the notes, texts of', 'the page about a question, and', 'what was done so far. With', 'Chrome sometimes a picture.']);
  list(east + 32, 624, 'Does not get', ['Your passwords, the cookies', 'and the saved sign-ins.']);
  return s;
}

/** A real page, what the small model makes of it, and the notes. */
export function notes(theme) {
  const c = colors(theme);
  const e = ranking();
  const [W, H] = [1280, 824];
  const s = new Sheet(W, H, { ground: c.ground, title: `From a page to its notes. ${e.site} has ${e.controls} controls and ${count(e.tokens)} tokens. A small model gives every control a chance, for example ${e.chances.slice(0, 2).map(([k, p]) => `${k} ${p.toFixed(2)} %`).join(' and ')}. The notes keep ${e.kept} controls and ${count(e.notes)} tokens.` });
  s.text(`A real page. The task: “${e.task}”`, 48, 62, { size: 30, fill: c.soft });
  const title = (x, y, text, soft) => { s.text(text, x, y, { font: head, size: 36, fill: c.ink }); s.text(soft, x + head.width(text, 36) + 13, y, { size: 25, fill: c.soft }); };
  const [a, b, d] = [48, 408, 806];

  // Every control is one mark, in the order of the page.
  title(a, 132, 'The page', `${e.controls} controls`);
  let y = 168;
  let k = 0;
  for (const [name, all] of e.groups) {
    const own = e.order.slice(k, k + all);
    s.text(name, a, y + 4, { font: body, size: 18.5, fill: c.ink });
    y += 16;
    own.forEach((on, i) => s.add(`<rect x="${a + (i % 13) * 24}" y="${y + Math.floor(i / 13) * 18}" width="20" height="13" rx="2.5" fill="${on ? c.road : c.edge}"/>`));
    y += Math.ceil(all / 13) * 18 + 22;
    k += all;
  }
  for (const [x, fill, text] of [[a, c.road, `${e.kept} are kept`], [a + 124, c.edge, `${e.controls - e.kept} are left out`]]) {
    s.add(`<rect x="${x}" y="${y - 10}" width="20" height="13" rx="2.5" fill="${fill}"/>`);
    s.text(text, x + 28, y + 2, { font: body, size: 17, fill: c.soft });
  }

  title(b, 132, 'A chance for each', 'without an AI');
  const most = e.chances[0][1];
  e.chances.forEach(([name, chance], i) => {
    const top = 156 + i * 56;
    const long = Math.max(3, (chance / most) * 230);
    s.text(name, b, top + 16, { font: body, size: 18.5, fill: c.ink });
    s.add(`<rect x="${b}" y="${top + 24}" width="${num(long)}" height="17" rx="3" fill="${c.road}"/>`);
    s.text(`${chance.toFixed(chance < 10 ? 1 : 0)} %`, b + long + 10, top + 40, { font: head, size: 24, fill: c.ink });
  });
  s.text('All the others together share the rest.', b, 450, { font: body, size: 17, fill: c.soft });

  title(d, 132, 'The notes', `${count(e.notes)} of ${count(e.tokens)} tokens`);
  s.add(`<rect x="${d}" y="152" width="426" height="306" rx="6" fill="${c.pad}"/>`);
  // The first lines that name a control, the first heading, and what was left out.
  const first = e.text.findIndex((l) => l.startsWith('#'));
  const fits = (l) => { const by = l.includes(' · ') ? ' · ' : ' '; const w = l.split(by); if (mono.width(l, 17.5) <= 390) return l; while (mono.width([...w, '…'].join(by), 17.5) > 390) w.pop(); return [...w, '…'].join(by); };
  const text = [...e.text.filter((l, i) => /\[\d+\]/.test(l) || i === first).slice(0, 8), '…', e.text.at(-1)].map(fits);
  text.forEach((t, i) => s.text(t, d + 18, 183 + i * 28, { font: /^#/.test(t) ? code : mono, size: 17.5, fill: /^(…|Not)/.test(t) ? c.soft : c.ink }));

  // Fact after fact pushes the control up or down.
  const w = e.why;
  const own = e.chances.find(([name]) => name === w.name)[1];
  title(a, 526, `Why ${w.name} gets ${own.toFixed(0)} %`, 'Facts about the link, each with a learned weight, are added up.');
  let sum = 0;
  const highest = Math.max(...w.facts.map(([, , v]) => (sum += v)));
  const [base, unit, step] = [756, Math.min(37, 175 / highest), 118.4];
  sum = 0;
  w.facts.forEach(([one, two, v], i) => {
    const x = a + i * step;
    const [hi, lo] = [Math.max(sum, sum + v), Math.min(sum, sum + v)].map((p) => base - p * unit);
    s.add(`<rect x="${num(x)}" y="${num(hi)}" width="86" height="${num(lo - hi)}" rx="3" fill="${v > 0 ? c.road : c.other}"/>`);
    s.add(`<path d="M${num(x + 86)} ${num(base - (sum + v) * unit)}H${num(x + step)}" stroke="${c.other}" stroke-width="1.5"/>`);
    s.text(`${v > 0 ? '+' : '−'}${Math.abs(v).toFixed(2)}`, x + 43, v > 0 ? hi - 8 : lo + 23, { font: head, size: 22, fill: c.ink, anchor: 0.5 });
    sum += v;
    s.text(one, x, base + 26, { font: body, size: 16, fill: c.ink });
    s.text(two, x, base + 46, { font: body, size: 16, fill: c.ink });
  });
  const x = a + w.facts.length * step;
  s.add(`<rect x="${num(x)}" y="${num(base - w.points * unit)}" width="118" height="${num(w.points * unit)}" rx="3" fill="${c.mark}"/>`);
  s.text(w.points.toFixed(2), x + 59, base - w.points * unit / 2 + 12, { font: head, size: 34, fill: c.onMark, anchor: 0.5 });
  s.text('against all', x, base + 26, { font: body, size: 16, fill: c.ink });
  s.text(`the others: ${own.toFixed(0)} %`, x, base + 46, { font: body, size: 16, fill: c.ink });
  return s;
}
