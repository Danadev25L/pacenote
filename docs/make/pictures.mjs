/** Every picture of the README and the docs, in a light and a dark version. */
import { fonts, middle, num, Pen, Sheet } from './draw.mjs';
import { name } from './name.mjs';

const { head, label, mono, code, body, strong } = fonts;

/** The colours come from the replay report of the tool (js/replay.css). By day the ground is the yellow of its marker. */
export const THEMES = {
  light: { ground: '#dfe5e8', ink: '#11171b', soft: '#55626b', road: '#171c1f', paint: '#ffe04a', other: '#74838c', edge: '#b4c0c7', pad: '#f7f9fa', mark: '#ffe04a', onMark: '#11171b', finish: '#fff', bad: '#b32600', good: '#0b6b3a', sign: { ground: '#ffe04a', road: '#171c1f', paint: '#ffe04a', ink: '#11171b', soft: '#4d4410' } },
  dark: { ground: '#0e1418', ink: '#e3e9ed', soft: '#92a0aa', road: '#ffe04a', paint: '#0e1418', other: '#5f6d77', edge: '#2b363e', pad: '#1a242a', mark: '#ffe04a', onMark: '#11171b', finish: '#0e1418', bad: '#ff8a66', good: '#6fd39b', sign: { ground: '#0e1418', road: '#ffe04a', paint: '#0e1418', ink: '#e3e9ed', soft: '#92a0aa' } },
};

export const count = (n) => Math.round(n).toLocaleString('en-US');

/** Draws roads: first the asphalt, then the broken line in the middle. */
export function pave(sheet, roads, { wide, road, paint, clear = 21, line = 3.4, dash, gap }) {
  sheet.add(`<g fill="none" stroke-linejoin="round"><path d="${roads.map((r) => r.d).join('')}" stroke="${road}" stroke-width="${wide}"/><path d="${middle(roads, { clear, dash, gap })}" stroke="${paint}" stroke-width="${line}"/></g>`);
}

/** The car, seen from above. It looks to the east, as a road without a turn does. */
export const car = () => `<rect x="-21" y="-11.5" width="42" height="23" rx="8" fill="#fff" stroke="#11171b" stroke-width="4"/><path d="M4-7.5L11-6.5Q13 0 11 6.5L4 7.5Q6 0 4-7.5ZM-15-6L-10-7Q-11.5 0-10 7L-15 6Q-16 0-15-6Z" fill="#11171b"/>`;

/** The name, the line below it, and two cars that need as long as the measured runs did. */
export function banner(theme, n) {
  const c = THEMES[theme].sign;
  const { first, second } = n.live;
  const s = new Sheet(1280, 360, { ground: c.ground, title: `Pacenote. Lets an AI do tasks on websites, and remembers the way. First time ${first.seconds} seconds, second time ${second.seconds} seconds.`,
    style: '.still{display:none}@media (prefers-reduced-motion:reduce){.still{display:inline}.go{display:none}}' });
  const [x, y] = [112, 184];
  const [before, after] = [230, 340];
  const it = name({ before, after });
  const move = (p) => p.map((a, b) => [a + x, b + y]);
  const [winding, straight] = [it.winding, it.straight].map(move);
  pave(s, [...it.roads.map(move), straight], { wide: it.wide, ...c });

  // Both start together, one behind the other. The first time takes the way through the letters.
  const [left, right] = [x - before, x + it.width + after];
  const [come, wait, stay, leave] = [0.9, 0.5, 2, 1.1];
  const all = come + wait + first.seconds + stay + leave;
  const runs = [[winding, 10, first.seconds, 1158], [straight, 62, second.seconds, 1210]].map(([road, from, seconds, to]) => ({ road, seconds, from: from - left, to: road.length - (right - to) }));
  for (const { road, seconds, from, to } of runs) {
    const times = [0, come, come + wait, come + wait + seconds, all - leave, all].map((t) => Number((t / all).toFixed(4))).join(';');
    const points = [from - 80, from, from, to, to, to + 130].map((l) => Number((l / road.length).toFixed(4))).join(';');
    const [sx, sy] = road.after(from);
    s.add(`<g class="go" transform="translate(${num(sx)} ${num(sy)})"><g>${car()}<animateMotion dur="${num(all)}s" repeatCount="indefinite" rotate="auto" calcMode="spline" keyTimes="${times}" keyPoints="${points}" keySplines="0 .6 .5 1;0 0 1 1;0 0 1 1;0 0 1 1;.5 0 1 .6" path="${road.map((a, b) => [a - sx, b - sy]).d}"/></g></g>`);
  }
  // Who wants no movement sees the moment in which the second time is done.
  for (const { road, from, to, seconds } of runs) {
    const l = from + ((to - from) * second.seconds) / seconds;
    const [[ax, ay], [bx, by], [px, py]] = [road.after(l - 3), road.after(l + 3), road.after(l)];
    s.add(`<g class="still" transform="translate(${num(px)} ${num(py)})rotate(${num((Math.atan2(by - ay, bx - ax) * 180) / Math.PI)})">${car()}</g>`);
  }

  s.text('Lets an AI do tasks on websites, and remembers the way.', 96, 330, { size: 44, fill: c.ink });
  const end = { anchor: 1 };
  s.text('1st time', 1232, 66, { size: 32, fill: c.soft, ...end }).text(`${first.seconds.toFixed(1)} s`, 1232, 114, { font: head, size: 54, fill: c.ink, ...end });
  s.text('2nd time', 1232, 162, { size: 32, fill: c.soft, ...end }).text(`${second.seconds.toFixed(1)} s`, 1232, 210, { font: head, size: 54, fill: c.ink, ...end });
  return s;
}

/** The broken line on a part of a road. */
export function dashes(sheet, road, from, to, { paint, line = 3.4, dash = 15, gap = 12 }) {
  let d = '';
  for (let l = from; l + dash <= to; l += dash + gap) d += `M${[0, 0.25, 0.5, 0.75, 1].map((t) => road.after(l + t * dash).map(num).join(' ')).join('L')}`;
  sheet.add(`<path d="${d}" fill="none" stroke="${paint}" stroke-width="${line}"/>`);
}

/** The line at the end of a stage. */
export const finish = (x, y, wide, color) => {
  const a = wide / 5;
  let d = '';
  for (let row = 0; row < 5; row++) for (let col = 0; col < 3; col++) if ((row + col) % 2 === 0) d += `M${num(x + col * a)} ${num(y - wide / 2 + row * a)}h${num(a)}v${num(a)}h${num(-a)}z`;
  return `<path d="${d}" fill="${color}"/>`;
};

/** One real task: the first time from page to page with the AI, the second time on the known way. */
export function how(theme, n) {
  const c = THEMES[theme];
  const { example: e } = n;
  const [W, H] = [1280, 900];
  const WIDE = 42;
  const s = new Sheet(W, H, { ground: c.ground, title: `How it works. The task: ${e.task} The first time the AI reads short notes of three pages and answers with one line each time, ${e.first.seconds} seconds. The second time the same steps are taken without an AI, ${e.second.seconds} seconds.` });
  const [y1, y2, y3, y4] = [252, 446, 640, 822];
  const bend = (y2 - y1) / 2;
  const [left, right] = [152, 1128];
  const road = new Pen(-20, y1, 0).go(right + 20).right(bend, 180).go(right - left).left(bend, 180).go(W + 20 - left);
  const known = new Pen(-20, y4, 0).go(W + 40);
  s.add(`<path d="${road.d}${known.d}" fill="none" stroke="${c.road}" stroke-width="${WIDE}"/>`);
  const at = { row1: (x) => x + 20, row2: (x) => right + 20 + Math.PI * bend + right - x, row3: (x) => right + 20 + 2 * Math.PI * bend + right - left + x - left };

  s.text(`“${e.task}”`, 48, 66, { size: 46, fill: c.ink });
  const line = (y, title, text, seconds) => {
    s.text(title, 48, y, { font: head, size: 38, fill: c.ink });
    s.text(text, 48 + head.width(title, 38) + 16, y, { size: 30, fill: c.soft });
    s.text(`${seconds.toFixed(1)} s`, W - 48, y, { font: head, size: 54, fill: c.ink, anchor: 1 });
  };
  line(132, 'First time', 'The AI reads short notes, not the page, and answers with one line.', e.first.seconds);
  line(778, 'Second time', 'The way is known. The AI is asked only where the website has changed.', e.second.seconds);

  // The road goes through every page at the line that the AI chose.
  const SIZE = 18.5;
  const STEP = 27;
  const card = (x, y, wide, stop, lines, chosen) => {
    const top = y - WIDE / 2 - chosen * STEP - 48;
    const bottom = y + WIDE / 2 + (lines.length - 1 - chosen) * STEP + 14;
    s.add(`<rect x="${x}" y="${num(top)}" width="${wide}" height="${num(bottom - top)}" rx="6" fill="${c.pad}"/><rect x="${x}" y="${y - WIDE / 2}" width="${wide}" height="${WIDE}" fill="${c.mark}"/>`);
    s.text(stop.page, x + 18, top + 33, { size: 27, fill: c.ink });
    s.text(`${stop.shown} of ${stop.of} controls`, x + wide - 18, top + 33, { size: 23, fill: c.soft, anchor: 1 });
    lines.forEach((text, i) => {
      const base = i < chosen ? y - WIDE / 2 - (chosen - i - 1) * STEP - 9 : i > chosen ? y + WIDE / 2 + (i - chosen) * STEP - 6 : y + 6.5;
      s.text(text, x + 18, base, { font: i === chosen ? code : mono, size: SIZE, fill: i === chosen ? c.onMark : c.soft });
    });
  };
  card(48, y1, 542, e.stops[0], ['nav Site: [2] button Main menu', '[4] search field Search Wikipedia', '[5] button Search', 'nav Views: [12] View source · [13] View …'], 1);
  card(612, y2, 506, e.stops[1], ['- [358] Sydney Opera House', '- [360] Opera House, Sydney', '- [361] Jørn Utzon · (category Sydney …', '- [363] Peter Hall (architect)'], 2);
  card(172, y3, 530, e.stops[2], ['# Jørn Utzon', '- Born · Jørn Oberg Utzon 9 April 1918 …', '- Architect', '- Buildings · [477] Sydney Opera House'], 1);

  // What the AI said is painted on the road.
  const say = { font: code, size: 22.5, fill: c.paint };
  const wide = (t) => code.width(t, say.size);
  const words = ['type 4 Sydney Opera House architect +enter', 'click "Jørn Utzon"', 'done … born in 1918 …'];
  s.along(road, words[0], at.row1(612), say);
  const back = new Pen(left, y2, 0).go(right - left);
  const mid = (612 - left - wide(words[1])) / 2;
  s.along(back, words[1], mid, say);
  s.along(road, words[2], at.row3(730), say);
  dashes(s, road, 8, at.row1(48) - 6, c);
  dashes(s, road, at.row1(612) + wide(words[0]) + 16, at.row2(1118) - 8, c);
  dashes(s, road, at.row2(612) + 14, at.row2(left + mid + wide(words[1])) - 12, c);
  dashes(s, road, at.row2(left + mid) + 14, at.row3(172) - 8, c);
  dashes(s, road, at.row3(730) + wide(words[2]) + 18, at.row3(1184), c);

  const again = [`type "Sydney Opera House architect" +enter`, words[1], 'read "1918"'];
  const GAP = 68;
  let x = 48 + 20; // the road begins 20 to the left of the picture
  dashes(s, known, 8, x - 10, c);
  for (const t of again) {
    s.along(known, t, x, say);
    x += wide(t) + GAP;
    if (t !== again.at(-1)) dashes(s, known, x - GAP + 13, x - 12, c);
  }
  s.add(finish(1192, y3, WIDE, c.finish), finish(1192, y4, WIDE, c.finish));
  // The car shows in which direction the second row is driven.
  const [px, py] = road.after(at.row2(left) + Math.PI * bend * 0.5);
  s.add(`<g transform="translate(${num(px)} ${num(py)})rotate(90)scale(1.15)">${car()}</g>`);
  const calls = (k) => (k ? `${k} AI calls` : 'none');
  s.text(`A real run on Wikipedia, ${e.day}: ${calls(e.first.calls)} the first time, ${calls(e.second.calls)} the second time.`, 48, 880, { size: 24, fill: c.soft });
  return s;
}

/** What the AI has to read, as bars on one scale. The bars of Pacenote are roads, the others are plain. */
export function numbers(theme, n) {
  const c = THEMES[theme];
  const [W, H] = [1280, 800];
  const [LEFT, RIGHT, THICK] = [48, 1232, 32];
  const { notes } = n.exam;
  // The full page was shown in two ways. The better one counts.
  const page = [n.exam.quote, n.exam.page].filter(Boolean).sort((a, b) => b.right - a.right)[0];
  const { playwright, first, second } = n.mcp;
  const s = new Sheet(W, H, { ground: c.ground, title: `Tokens the AI has to read. One step: the whole page ${count(page.tokens)}, the notes of Pacenote ${count(notes.tokens)}. One task with an MCP server: Playwright MCP ${count(playwright.tokens)}, Pacenote ${count(first.tokens)} the first time and ${count(second.tokens)} the second time.` });
  const scale = 880 / Math.max(page.tokens, playwright.tokens, first.tokens);

  const group = (y, title, text) => {
    s.text(title, LEFT, y, { font: head, size: 42, fill: c.ink });
    s.text(text, LEFT + head.width(title, 42) + 16, y, { size: 30, fill: c.soft });
  };
  const bar = (y, title, tokens, { ours, right = '' }) => {
    const long = tokens * scale;
    const [mid, end] = [y + 32, LEFT + long];
    s.text(title, LEFT, y, { size: 32, fill: c.ink });
    s.add(`<path d="M${LEFT} ${mid - THICK / 2}H${num(end - 4)}q4 0 4 4v${THICK - 8}q0 4-4 4H${LEFT}z" fill="${ours ? c.road : c.other}"/>`);
    if (ours) {
      dashes(s, new Pen(LEFT, mid, 0).go(long), 8 + ((long - 54) % 27), long - 46, c);
      s.add(`<g transform="translate(${num(end - 23)} ${mid})scale(.85)">${car()}</g>`);
    }
    s.text(count(tokens), end + 14, mid + 15, { font: head, size: 44, fill: c.ink });
    if (right) s.text(right, RIGHT, mid + 13, { size: 36, fill: c.ink, anchor: 1 });
  };

  s.text('Tokens the AI has to read', LEFT, 68, { size: 46, fill: c.ink });
  group(140, 'One step', `${n.exam.steps} recorded steps on ${n.exam.sites} websites, ${n.exam.model}`);
  bar(190, 'The whole page', page.tokens, { right: `${page.right} right` });
  bar(288, 'The notes of Pacenote', notes.tokens, { ours: true, right: `${notes.right} right` });
  group(410, 'One task with an MCP server', `${n.mcp.tasks} tasks on real websites, ${n.mcp.model}`);
  const all = (k) => ({ right: `${k.right} right` });
  bar(460, n.mcp.other, playwright.tokens, all(playwright));
  bar(558, 'Pacenote, the first time', first.tokens, { ours: true, ...all(first) });
  bar(656, 'Pacenote, the second time', second.tokens, { ours: true, ...all(second) });
  s.text('A recorded step counts as right only if it is the same step the person took. Other good steps count as wrong.', LEFT, 766, { size: 25, fill: c.soft });
  return s;
}

/** The big lettering that stands still: the second time is done, the first is still on its way. */
export function lettering(s, c, n, { x, y, size, before, after, stop }) {
  const it = name({ before, after });
  const move = (p) => p.map((a, b) => [x + a * size, y + b * size]);
  const [winding, straight] = [it.winding, it.straight].map(move);
  pave(s, [...it.roads.map(move), straight], { ...c, wide: it.wide * size, clear: 21 * size, line: 3.4 * size, dash: 15 * size, gap: 12 * size });
  const { first, second } = n.live;
  for (const [road, part] of [[winding, second.seconds / first.seconds], [straight, 1]]) {
    const l = before * size + (road.length - before * size - stop) * part;
    const [[ax, ay], [bx, by], [px, py]] = [road.after(l - 3), road.after(l + 3), road.after(l)];
    s.add(`<path d="M${[-36, -18, 0, 18, 36].map((d) => road.after(l + d * size).map(num).join(' ')).join('L')}" fill="none" stroke="${c.road}" stroke-width="${num(9 * size)}"/>`); // no dashes next to the car
    s.add(`<g transform="translate(${num(px)} ${num(py)})rotate(${num((Math.atan2(by - ay, bx - ax) * 180) / Math.PI)})scale(${size})">${car()}</g>`);
  }
}

/** What people see when somebody sends a link to the project. */
export function social(n) {
  const c = THEMES.light.sign;
  const { first, second } = n.live;
  const s = new Sheet(1280, 640, { ground: c.ground, title: 'Pacenote. Lets an AI do tasks on websites, and remembers the way.' });
  lettering(s, c, n, { x: 76, y: 292, size: 1.16, before: 90, after: 60, stop: 62 });
  s.text('Lets an AI do tasks on websites,', 58, 478, { size: 66, fill: c.ink });
  s.text('and remembers the way.', 58, 556, { size: 66, fill: c.ink });
  const end = { anchor: 1 };
  s.text('1st time', 1040, 478, { size: 44, fill: c.soft, ...end }).text(`${first.seconds.toFixed(1)} s`, 1222, 478, { font: head, size: 66, fill: c.ink, ...end });
  s.text('2nd time', 1040, 556, { size: 44, fill: c.soft, ...end }).text(`${second.seconds.toFixed(1)} s`, 1222, 556, { font: head, size: 66, fill: c.ink, ...end });
  return s;
}
