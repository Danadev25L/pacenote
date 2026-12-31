//! Many tasks at once.

mod fake;
mod site;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fake::{answer, has, numbers};
use futures_util::future::BoxFuture;
use pacenote::agent::{Memory, Options, Strong};
use pacenote::ai::{Ai, Answer, Question};
use pacenote::batch::{Job, Many, batch};
use pacenote::trail::Trails;
use pacenote::{Error, Result};
use regex::Regex;
use serde_json::json;

/// An AI that knows how to book a table, whoever it is for. It counts how many ask it at the same time.
#[derive(Default)]
struct Booker {
    now: AtomicUsize,
    most: AtomicUsize,
}

impl Booker {
    fn reply(q: &Question) -> String {
        let goal = q.text.lines().find_map(|l| l.split_once("TASK: ")).map_or("", |(_, goal)| goal);
        let who = Regex::new(r"for (.+?) with (\d guests?)").expect("a pattern").captures(goal);
        if q.system.starts_with("You check") {
            return json!({ "done": true, "missing": "" }).to_string();
        }
        if q.system.starts_with("You turn one") {
            let inputs: Vec<_> =
                who.iter().flat_map(|w| [json!({ "name": "name", "value": &w[1] }), json!({ "name": "guests", "value": &w[2] })]).collect();
            return json!({ "inputs": inputs, "answer": false }).to_string();
        }
        if q.text.contains("PAGE: Booked") {
            return "done Booked".into();
        }
        match who {
            Some(w) => numbers(&format!("type <Name> {}\nselect <Guests> {}\nclick <Book now>", &w[1], &w[2]), &q.text),
            None => "fail this is not about a table".into(),
        }
    }
}

impl Ai for Booker {
    fn model(&self) -> &str {
        "fake"
    }

    fn ask(&self, q: Question) -> BoxFuture<'_, Result<Answer>> {
        Box::pin(async move {
            self.most.fetch_max(self.now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(60)).await;
            self.now.fetch_sub(1, Ordering::SeqCst);
            Ok(answer(&Booker::reply(&q), q.schema.is_some()))
        })
    }
}

fn job(task: &str, start: &str, ai: &Arc<Booker>) -> Job {
    let o = Options { start: start.into(), ai: Some(ai.clone()), strong: Strong::Off, ..Default::default() };
    Job { task: task.into(), o }
}

const GUESTS: [&str; 5] = ["Ana with 1 guest", "Bo with 2 guests", "Cy with 3 guests", "Di with 1 guest", "Ed with 2 guests"];

#[test]
fn a_batch_the_first_one_learns_the_way_the_others_follow_without_the_ai() {
    site::run(async {
        let (site, browser) = (site::Site::start().await, site::browser().await);
        let start = format!("{}/form", site.url);
        let dir = std::env::temp_dir().join(format!("pacenote-batch-{}", std::process::id()));
        let ai = Arc::new(Booker::default());
        let mut jobs: Vec<Job> = GUESTS.iter().map(|x| job(&format!("Book a table for {x}"), &start, &ai)).collect();
        jobs.push(job("Sell the restaurant", &start, &ai));
        jobs.push(job("Book a table for Flo with 2 guests", "http://127.0.0.1:1/", &ai));
        let seen: Arc<Mutex<Vec<usize>>> = Arc::default();
        let told = seen.clone();
        let many = Many {
            browser: Some(browser.clone()),
            trails: Memory::Given(Trails::new(&dir)),
            parallel: 4,
            done: Some(Arc::new(move |i, _| told.lock().unwrap().push(i))),
            ..Default::default()
        };
        let all = batch(&jobs, many).await.expect("results");
        let _ = std::fs::remove_dir_all(&dir);
        let why: Vec<_> = all.iter().map(|r| r.why.as_str()).collect();
        assert_eq!(all.iter().map(|r| r.ok).collect::<Vec<_>>(), [true, true, true, true, true, false, false], "{why:?}");
        assert_eq!(all.iter().map(|r| r.known).collect::<Vec<_>>(), [false, true, true, true, true, false, false]);
        has(&all[2].url, r"who=Cy.*guests=3\+guests");
        assert_eq!(seen.lock().unwrap().len(), 7);
        assert_eq!(all[1..5].iter().map(|r| r.spent.calls).sum::<u32>(), 0);

        let slow = Arc::new(Booker::default());
        let jobs: Vec<Job> = GUESTS[..4].iter().map(|x| job(&format!("Book a table for {x}"), &start, &slow)).collect();
        batch(&jobs, Many { browser: Some(browser), trails: Memory::Off, parallel: 2, ..Default::default() }).await.expect("results");
        assert_eq!(slow.most.load(Ordering::SeqCst), 2, "never more at once than allowed");
    });
}

/// An AI that cannot be asked
struct NoKey;

impl Ai for NoKey {
    fn model(&self) -> &str {
        "m"
    }

    fn ask(&self, _: Question) -> BoxFuture<'_, Result<Answer>> {
        Box::pin(async { Err(Error::last("no key")) })
    }
}

#[test]
fn a_batch_stops_when_there_is_no_ai_at_all() {
    site::run(async {
        let (site, browser) = (site::Site::start().await, site::browser().await);
        let jobs = ["a", "b"].map(|task| {
            let start = format!("{}/form", site.url);
            Job { task: task.into(), o: Options { start, ai: Some(Arc::new(NoKey)), strong: Strong::Off, ..Default::default() } }
        });
        let e = batch(&jobs, Many { browser: Some(browser), trails: Memory::Off, ..Default::default() }).await.expect_err("nobody to ask");
        assert!(e.text.contains("no key"), "{}", e.text);
    });
}
