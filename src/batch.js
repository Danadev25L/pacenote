/** Many tasks at once: one browser, many pages, one memory. */
import { Agent } from './agent.js';
import { Browser } from './engine.js';
import { Trails } from './trail.js';
import { keys } from './words.js';

/** Tasks that begin at the same place and use mostly the same words are the same kind of task. */
function kinds(jobs) {
  const out = [];
  for (const job of jobs) {
    const words = new Set(keys(job.task));
    const kind = out.find((k) => k.start === job.start && [...words].filter((w) => k.words.has(w)).length >= 0.6 * Math.max(words.size, k.words.size));
    if (kind) kind.jobs.push(job); else out.push({ start: job.start, words, jobs: [job] });
  }
  return out;
}

/**
 * The first task of every kind goes ahead and learns the way. The others follow on it.
 * @param {{task: string, start?: string}[]} jobs
 * @param {import('./agent.js').Options & {parallel?: number, done?: (r: object, job: object) => void}} [o]
 * @returns {Promise<import('./agent.js').Result[]>} in the order of the jobs
 */
export async function batch(jobs, o = {}) {
  const { parallel = 4, done = () => {}, ...rest } = o;
  const trails = rest.trails === false ? false : rest.trails || new Trails();
  const browser = rest.browser || await Browser.launch({ browser: rest.engine, pages: Math.max(64, parallel * 2) });
  const out = new Map();
  const one = async (job) => {
    const { task, ...mine } = job;
    let r;
    try { r = await new Agent({ ...rest, browser, trails, ...mine }).run(task); } catch (e) { if (e.final) throw e; r = { ok: false, answer: '', why: e.message, turns: 0, actions: 0, spent: { calls: 0, in: 0, out: 0, cost: 0 }, ms: 0, known: false, route: null, url: mine.start || '', trace: null }; }
    out.set(job, r);
    done(r, job);
  };
  // Whoever is free takes the next task that does not have to wait for another one.
  const ready = [];
  const wake = [];
  let open = jobs.length;
  const add = (l) => { ready.push(...l); while (wake.length && ready.length) wake.shift()(); };
  const all = kinds(jobs);
  const follow = new Map(all.map((k) => [k.jobs[0], trails ? k.jobs.slice(1) : []]));
  add(all.flatMap((k) => (trails ? [k.jobs[0]] : k.jobs)));
  try {
    await Promise.all(Array.from({ length: Math.min(parallel, jobs.length) }, async () => {
      while (open) {
        if (!ready.length) { await new Promise((ok) => { wake.push(ok); }); continue; }
        const job = ready.shift();
        try { await one(job); } finally { open--; if (!open) while (wake.length) wake.shift()(); }
        add(follow.get(job) || []);
      }
    }));
  } finally { if (!rest.browser) await browser.close(); }
  return jobs.map((j) => out.get(j));
}
