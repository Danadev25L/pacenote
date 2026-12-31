/**
 * Downloads the recorded tasks for the exam: 325 tasks that people did on 62 websites, from Mind2Web
 * (https://huggingface.co/datasets/osunlp/Mind2Web, CC BY 4.0).
 *
 *   node bench/get.mjs            reads 2 GB, keeps 1 GB in bench/data/tasks
 *
 * It takes all tasks that are complete in the first 205 MB of each of the 11 training files.
 * The set is fixed, so everybody measures on the same steps. After that: node bench/prepare.mjs
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { data, pool } from './pages.mjs';

const BYTES = 205_000_002;
const from = process.env.MIND2WEB || 'https://huggingface.co/datasets/osunlp/Mind2Web/resolve/main/data/train';
const out = join(data, 'tasks');
mkdirSync(out, { recursive: true });

/** Cuts whole objects out of a long JSON list while it is still coming in. */
function cutter(found) {
  let depth = 0;
  let text = false;
  let skip = false;
  let kept = [];
  return (chunk) => {
    let start = depth > 0 ? 0 : -1;
    for (let i = 0; i < chunk.length; i++) {
      const c = chunk[i];
      if (skip) skip = false;
      else if (text) { if (c === 92) skip = true; else if (c === 34) text = false; } else if (c === 34) text = true;
      else if (c === 123) { if (!depth++) start = i; } else if (c === 125 && !--depth) { found(Buffer.concat([...kept, chunk.subarray(start, i + 1)])); kept = []; start = -1; }
    }
    if (start >= 0) kept.push(Buffer.from(chunk.subarray(start)));
  };
}

function keep(raw) {
  const t = JSON.parse(raw.toString('utf8'));
  const actions = t.actions.map((a) => ({ uid: a.action_uid, op: a.operation, pos: a.pos_candidates.map((p) => ({ id: p.backend_node_id, tag: p.tag, attrs: p.attributes })), html: a.raw_html }));
  writeFileSync(join(out, `${t.annotation_id}.json`), JSON.stringify({ id: t.annotation_id, site: t.website, domain: t.domain, sub: t.subdomain, goal: t.confirmed_task, reprs: t.action_reprs, actions }));
}

const files = process.argv[2] ? process.argv[2].split(',') : Array.from({ length: 11 }, (_, i) => String(i));
const counts = await pool(files, 4, async (i) => {
  let n = 0;
  let at = 0;
  const feed = cutter((raw) => { keep(raw); n++; });
  for (let tries = 0; at < BYTES; tries++) {
    try {
      const r = await fetch(`${from}/train_${i}.json`, { headers: { range: `bytes=${at}-${BYTES - 1}` } });
      if (r.status === 416) break;
      if (r.status !== 206) throw new Error(`answer ${r.status}`);
      for await (const chunk of r.body) { feed(chunk); at += chunk.length; }
      break;
    } catch (e) {
      // The line broke: go on where it stopped.
      if (tries > 4) throw e;
      await new Promise((ok) => { setTimeout(ok, 2000 * (tries + 1)); });
    }
  }
  console.log(`train_${i}.json: ${n} tasks out of ${(at / 1e6).toFixed(0)} MB`);
  return n;
});
console.log(`${counts.reduce((a, b) => a + b, 0)} tasks in ${out}`);
