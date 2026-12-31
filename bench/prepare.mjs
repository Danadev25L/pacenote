/**
 * Opens every recorded step in Lightpanda, reads it with Pacenote's page reader and saves
 * the result, together with the numbers of the controls a person marked as right.
 *
 *   node bench/prepare.mjs            splits the work over four processes
 */
import { spawn } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { Browser } from '../src/engine.js';
import { data, pool, revive, sameTarget, serve, tasks } from './pages.mjs';

const SHARDS = 4;
const shard = process.argv[2] ? Number(process.argv[2]) : -1;
if (shard < 0) {
  const codes = await Promise.all(Array.from({ length: SHARDS }, (_, i) => new Promise((ok) => spawn(process.execPath, [process.argv[1], String(i)], { stdio: 'inherit' }).on('exit', ok))));
  process.exit(Math.max(...codes));
}
const all = tasks((_, i) => i % SHARDS === shard);
const site = await serve(all);
const browser = await Browser.launch();
const out = join(data, 'read');
mkdirSync(out, { recursive: true });
const steps = all.reduce((n, t) => n + t.actions.length, 0);
const t0 = Date.now();
// Every task gets a page of its own, as in real life, so the numbers of the controls stay small.
const rows = (await pool(all, 8, async (t) => {
  const done = [];
  let page = null;
  for (const [i, a] of t.actions.entries()) {
    try {
      page ??= await browser.newPage({ before: [`(${revive})(false)`] });
      await page.goto(`${site.url}/${t.id}/${i}`, { timeout: 15000 });
      const t1 = performance.now();
      const snap = await page.index();
      const ms = performance.now() - t1;
      const controls = snap.nodes.filter((n) => n.k === 'control').map((n) => n.i);
      const targets = snap.nodes.filter((n) => n.i).map((n) => n.i);
      const right = await page.eval(`(() => { const same = ${sameTarget}; const ids = ${JSON.stringify(a.pos.map((p) => p.id))}; return ${JSON.stringify(targets)}.filter((n) => same(window.__pacenote.elementOf(n), ids)); })()`);
      writeFileSync(join(out, `${t.id}.${i}.json`), JSON.stringify({ task: t.id, step: i, site: t.site, goal: t.goal, op: a.op, did: t.reprs, right, marked: a.pos.length, ms, snap }));
      done.push({ ok: true, ms, controls: controls.length, right: right.length, asControl: right.some((n) => controls.includes(n)), marked: a.pos.length });
    } catch (e) { page?.close(); page = null; done.push({ ok: false, id: `${t.id}.${i}`, why: e.message.slice(0, 160) }); }
  }
  page?.close();
  return done;
})).flat();
await browser.close();
site.close();
const ok = rows.filter((r) => r.ok);
const can = ok.filter((r) => r.marked);
const mid = (l) => l.sort((x, y) => x - y)[l.length >> 1];
console.log(`${ok.length} of ${steps} steps read, ${can.length} have a marked answer, ${can.filter((r) => r.right).length} of those are in our notes (${can.filter((r) => r.asControl).length} as a numbered control, the others as text).`);
console.log(`median ${mid(ok.map((r) => r.controls))} controls, ${mid(ok.map((r) => r.ms)).toFixed(0)} ms to read a page, ${((Date.now() - t0) / 1000).toFixed(0)} s in all`);
for (const r of rows.filter((x) => !x.ok).slice(0, 8)) console.log('failed', r.id, r.why);
