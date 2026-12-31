//! Many tasks at once: one browser, many pages, one memory.

use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;

use crate::agent::{Agent, Finished, Memory, Options};
use crate::engine::{Browser, Engine, Launch};
use crate::trail::Trails;
use crate::types::Result;
use crate::words::keys;

/// One of many tasks, with its own settings. The browser and the memory are shared, so they are said in `Many`.
#[derive(Clone, Default)]
pub struct Job {
    pub task: String,
    pub o: Options,
}

/// Is told about every task that has ended, with its place in the list.
pub type Done = Arc<dyn Fn(usize, &Finished) + Send + Sync>;

/// What all tasks have in common
#[derive(Clone)]
pub struct Many {
    /// how many are done at the same time
    pub parallel: usize,
    /// a browser that is already running
    pub browser: Option<Browser>,
    /// which one is started otherwise
    pub engine: Option<Engine>,
    pub trails: Memory,
    pub done: Option<Done>,
}

impl Default for Many {
    fn default() -> Self {
        Many { parallel: 4, browser: None, engine: None, trails: Memory::Usual, done: None }
    }
}

/// Tasks that begin at the same place and use mostly the same words are the same kind of task.
fn kinds(jobs: &[Job]) -> Vec<Vec<usize>> {
    struct Sort<'a> {
        start: &'a str,
        words: HashSet<String>,
        jobs: Vec<usize>,
    }
    let mut out: Vec<Sort> = Vec::new();
    for (at, job) in jobs.iter().enumerate() {
        let words: HashSet<String> = keys(&job.task).into_iter().collect();
        let same = |k: &&mut Sort| {
            let both = words.iter().filter(|w| k.words.contains(*w)).count();
            k.start == job.o.start && both as f64 >= 0.6 * words.len().max(k.words.len()) as f64
        };
        match out.iter_mut().find(same) {
            Some(kind) => kind.jobs.push(at),
            None => out.push(Sort { start: &job.o.start, words, jobs: vec![at] }),
        }
    }
    out.into_iter().map(|k| k.jobs).collect()
}

/// Does many tasks and returns what came of them, in the order of the jobs.
/// The first task of every kind goes ahead and learns the way. The others follow on it.
pub async fn batch(jobs: &[Job], many: Many) -> Result<Vec<Finished>> {
    let trails = match many.trails {
        Memory::Usual => Memory::Given(Trails::default()),
        other => other,
    };
    let parallel = many.parallel.max(1);
    if let Some(browser) = &many.browser {
        return all(jobs, browser, &trails, parallel, many.done).await;
    }
    let browser = Browser::launch(Launch { browser: many.engine, pages: Some((parallel * 2).max(64)), ..Launch::default() }).await?;
    let r = all(jobs, &browser, &trails, parallel, many.done).await;
    browser.close().await;
    r
}

async fn all(jobs: &[Job], browser: &Browser, trails: &Memory, parallel: usize, done: Option<Done>) -> Result<Vec<Finished>> {
    let learns = !matches!(trails, Memory::Off);
    let mut ready = VecDeque::new();
    let mut follow: Vec<Vec<usize>> = vec![Vec::new(); jobs.len()];
    for mut kind in kinds(jobs) {
        let rest = kind.split_off(if learns { 1 } else { kind.len() });
        follow[kind[0]] = rest;
        ready.extend(kind);
    }
    let mut out = vec![Finished::default(); jobs.len()];
    let mut open = FuturesUnordered::new();
    loop {
        // Whoever is free takes the next task that does not have to wait for another one.
        while open.len() < parallel
            && let Some(at) = ready.pop_front()
        {
            open.push(async move { (at, one(&jobs[at], browser, trails).await) });
        }
        let Some((at, r)) = open.next().await else { return Ok(out) };
        let r = r?;
        if let Some(done) = &done {
            done(at, &r);
        }
        out[at] = r;
        ready.extend(std::mem::take(&mut follow[at]));
    }
}

/// One task that fails does not stop the others, as long as they could still work.
async fn one(job: &Job, browser: &Browser, trails: &Memory) -> Result<Finished> {
    let o = Options { browser: Some(browser.clone()), trails: trails.clone(), ..job.o.clone() };
    match Agent::new(o).run(&job.task).await {
        Err(e) if !e.last => Ok(Finished { why: e.text, url: job.o.start.clone(), ..Finished::default() }),
        r => r,
    }
}
