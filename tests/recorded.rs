//! Does version 2 see the same pages as version 1? Both tests need files that version 1 has written, so they run only when asked.
//!
//! ```text
//! PACENOTE_PAGES=<folder with the recorded pages> PACENOTE_SEEN=<folder with what version 1 has just seen> \
//!   cargo test --test recorded -- --ignored --nocapture
//! ```
mod site;

use futures_util::StreamExt;
use pacenote::engine::{Browser, Open};
use pacenote::{Snap, js};
use serde_json::{Value, json};
use std::path::PathBuf;

fn folder(name: &str) -> PathBuf {
    PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("say in {name} where the files are")))
}

fn read(file: PathBuf) -> Value {
    serde_json::from_str(&js::mend(&std::fs::read_to_string(file).expect("a file"))).expect("JSON")
}

/// JavaScript has one kind of number: 3.0 and 3 are the same. An empty name or an empty list is the same as none.
/// And one page of the test website has a price that is never the same.
fn plain(mut v: Value) -> Value {
    match &mut v {
        Value::String(t) if t.contains("Rate: $") => return "Rate".into(),
        Value::Array(all) => all.iter_mut().for_each(|x| *x = plain(x.take())),
        Value::Object(all) => {
            all.retain(|key, x| !(key == "n" && x == "" || key == "o" && *x == json!([])));
            all.values_mut().for_each(|x| *x = plain(x.take()));
        }
        Value::Number(n) => {
            if let Some(whole) = n.as_f64().filter(|x| x.fract() == 0.0 && x.abs() < 9e15) {
                return (whole as i64).into();
            }
        }
        _ => {}
    }
    v
}

/// Nothing, if both pages are the same, or else the first place where they are not
fn differ(was: &Value, now: &Value) -> Option<String> {
    let (was, now) = (plain(was.clone()), plain(now.clone()));
    if was == now {
        return None;
    }
    for part in ["url", "title", "ready", "pictures", "elements"] {
        if was[part] != now[part] {
            return Some(format!("{part}: {} / {}", was[part], now[part]));
        }
    }
    for part in ["nodes", "lines"] {
        let list = |v: &Value| v[part].as_array().cloned().unwrap_or_default();
        let (a, b) = (list(&was), list(&now));
        if let Some(i) = (0..a.len().max(b.len())).find(|i| a.get(*i) != b.get(*i)) {
            let one = |v: Option<&Value>| v.map_or("nothing".into(), Value::to_string);
            return Some(format!("{part} {i} of {} / {}\n    {}\n    {}", a.len(), b.len(), one(a.get(i)), one(b.get(i))));
        }
    }
    Some("something else".into())
}

#[test]
#[ignore = "needs recorded pages"]
fn every_recorded_page_is_read_and_written_back() {
    let mut files: Vec<_> = std::fs::read_dir(folder("PACENOTE_PAGES")).expect("a folder").flatten().map(|f| f.path()).collect();
    files.retain(|f| f.extension().is_some_and(|e| e == "json"));
    files.sort();
    let mut wrong = 0;
    for file in &files {
        let was = read(file.clone())["snap"].take();
        let snap: Snap = serde_json::from_value(was.clone()).expect("a page");
        if let Some(how) = differ(&was, &json!(snap)) {
            wrong += 1;
            println!("{}\n  {how}", file.display());
        }
    }
    println!("{} of {} pages are the same", files.len() - wrong, files.len());
    assert_eq!(wrong, 0);
}

/// Opens an address like version 1 did, and says what is different.
async fn again(browser: &Browser, before: &str, one: &Value) -> Vec<String> {
    let before = if one["recorded"] == true { vec![before.to_string()] } else { vec![] };
    let page = browser.new_page(Open { before, ..Default::default() }).await.expect("a page");
    let mut wrong = vec![];
    let at = page.goto(one["url"].as_str().expect("an address")).await;
    match (&one["error"], at) {
        (Value::String(e), Err(now)) if now.to_string() == *e => {}
        (Value::Null, Ok(at)) => {
            if one["at"] != json!({ "url": at.url, "title": at.title, "status": at.status, "wall": at.wall }) {
                wrong.push(format!("at: {} / {at:?}", one["at"]));
            }
            for (name, plain) in [("snap", false), ("plain", true)] {
                match page.index_as(plain).await {
                    Ok(snap) => wrong.extend(differ(&one[name], &json!(snap)).map(|how| format!("{name}: {how}"))),
                    Err(e) => wrong.push(format!("{name}: {e}")),
                }
            }
        }
        (was, now) => wrong.push(format!("{was} / {now:?}")),
    }
    page.close().await;
    wrong
}

#[test]
#[ignore = "needs what version 1 has seen, and its server"]
fn reads_pages_like_version_1() {
    site::run(async {
        let browser = site::browser().await;
        let file = read(folder("PACENOTE_SEEN").join(format!("{}.json", browser.kind())));
        let (before, all) = (file["before"].as_str().expect("a script"), file["seen"].as_array().expect("pages"));
        let looks = futures_util::stream::iter(all).map(async |one| (one, again(&browser, before, one).await));
        let done: Vec<_> = looks.buffered(3).collect().await;
        let mut same = 0;
        for (one, wrong) in &done {
            same += usize::from(wrong.is_empty());
            for how in wrong {
                println!("{} {}\n  {how}", one["url"], one["site"]);
            }
        }
        println!("{same} of {} pages are the same in {}", all.len(), browser.kind());
        assert_eq!(same, all.len());
    });
}
