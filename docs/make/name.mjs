/**
 * The name as one road. The first time the car drives through all the letters, the second time it takes
 * the straight road below them. Both begin and end at the same places, as a task does.
 */
import { Pen } from './draw.mjs';

const rad = (deg) => (deg * Math.PI) / 180;

/**
 * @param {{before?: number, after?: number}} [o] how far the road goes on to the left and to the right of the name
 * @returns {{roads: Pen[], winding: Pen, straight: Pen, width: number, wide: number}} `width` of the name, `wide` is how wide the road is.
 *   The letters stand on y = 0, the straight road lies at y = 66.
 */
export function name({ before = 90, after = 200 } = {}) {
  const R = 41; // the bends of the letters
  const TALL = 114; // small letters, from the middle of the road to the middle of the road
  const DOWN = 66; // from the letters to the straight road
  const FOOT = 29; // the bend at the foot of a letter
  const WIDE = 31;
  const side = TALL - 2 * R;
  const LAP = 3; // where one piece of a letter goes on another, they lie over each other, or a thin slit shows
  const roads = [];
  const draw = (...l) => roads.push(...l);
  /** From the foot of one letter up to the next. */
  const on = (p) => p.left(FOOT, 90).left(48, 48);
  const way = new Pen(-before, DOWN, 0).go(before - DOWN / 2).left(DOWN / 2);
  let x = 0;

  // p
  draw(new Pen(-DOWN / 2 - 14, DOWN, 0).go(14).left(DOWN / 2).go(DOWN / 2 + TALL - R).right(R, 180).go(side));
  draw(new Pen(2 * R, -R - LAP, 90).go(LAP).right(R, 180), new Pen(R, 0, 0).go(R + 20).left(48, 48));
  way.go(DOWN / 2 + TALL - R).right(R, 180).go(side + R - 26).left(26).go(-6).left(48, 48);
  x += 2 * R + 56;

  // a
  draw(new Pen(x + 2 * R, R - TALL, -90).left(R, 180).go(side).left(R, 180).go(side + LAP));
  draw(on(new Pen(x + 2 * R, -TALL - WIDE / 2, 90).go(TALL + WIDE / 2 - FOOT)));
  on(way.meet(x, -R - 8, -90, 0.5).go(side - 8).right(R, 180).go(TALL - R - FOOT));
  x += 2 * R + 62;

  // c
  draw(new Pen(x + R + Math.sin(rad(50)) * R, R - TALL - Math.cos(rad(50)) * R, 230).left(R, 140).go(side).left(R).go(24).left(54, 50));
  way.meet(x + R, 0, 0, 0.42).go(24).left(54, 50);
  x += R + 62;

  const e = (end) => {
    const low = TALL / 2 - R - 2;
    draw(new Pen(x, -TALL / 2, 0).go(2 * R - 18).left(18));
    const p = new Pen(x + 2 * R, -TALL / 2 - 18, -90);
    way.meet(x, -R, -90, 0.5).go(2).right(low).go(2 * R - 18 - low).left(18);
    for (const q of [p, way]) end(q.go(TALL / 2 - 18 - R).left(R, 180).go(side).left(R).go(26));
    draw(p);
  };
  e((p) => p.go(17).left(52, 52));
  x += R + 26 + 17 + 41;

  // n
  draw(new Pen(x, WIDE / 2, -90).go(WIDE / 2 + TALL - R), on(new Pen(x, R - TALL + LAP, -90).go(LAP).right(R, 180).go(TALL - R - FOOT)));
  on(way.meet(x, -R - 14, -90, 0.4).go(side - 14).right(R, 180).go(TALL - R - FOOT));
  x += 2 * R + 62;

  // o
  draw(new Pen(x + 2 * R, R - TALL, -90).left(R, 180).go(side).left(R, 180).go(side + LAP));
  const over = 25; // half of the way from here to the t, whose bar begins at the shoulder of the o
  way.meet(x + R, 0, 0, 0.42).left(R).go(side).left(R, 180).go(side).left(R, 180).go(TALL - R - over).right(over, 180);
  x += 2 * R + 2 * over;

  // t
  draw(on(new Pen(x, -TALL - 46, 90).go(TALL + 46 - FOOT)), new Pen(x - 40, -TALL, 0).go(78));
  on(way.go(TALL - over - FOOT));
  x += 64;

  e((p) => p.right(DOWN / 2).left(DOWN / 2));
  const width = way.x;
  way.go(after);
  return { roads, winding: way, straight: new Pen(-before, DOWN, 0).go(before + width + after), width, wide: WIDE };
}
