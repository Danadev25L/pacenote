//! Does version 2 give the same answers as version 1?
//!
//! A script ran the JavaScript functions on thousands of recorded pages and wrote down what went in and
//! what came out, one JSON line each. Here the Rust functions get the same, and every line is compared.
//!
//! ```text
//! PACENOTE_GOLDEN=<folder with the lines> PACENOTE_PAGES=<folder with the recorded pages> \
//!   cargo test --release --test golden -- --ignored
//! ```

use pacenote::notes::{Ask, Past, changes, line, notes, row_label, write};
use pacenote::outline::{is_inside, lines, outline, text_below};
use pacenote::rank::{sign, signs};
use pacenote::{Cmd, Kind, Snap, compare, dates, js, read, say, seek, words};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

const THREADS: usize = 4;

fn folder(name: &str) -> PathBuf {
    PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("say in {name} where the files are")))
}

/// The lines of all files whose name begins like this
fn golden(name: &str) -> Vec<String> {
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(folder("PACENOTE_GOLDEN")).expect("the folder").map(|f| f.expect("a file").path()).collect();
    files.retain(|f| f.extension().is_some_and(|e| e == "jsonl") && f.file_name().is_some_and(|n| n.to_string_lossy().starts_with(name)));
    files.sort();
    files
        .iter()
        .flat_map(|f| std::fs::read_to_string(f).expect("a readable file").lines().map(str::to_string).collect::<Vec<_>>())
        .collect()
}

/// Numbers with a fraction may differ in the last digits, because the two languages work out logarithms a little differently.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap_or(0.0), y.as_f64().unwrap_or(1.0));
            x == y || (x - y).abs() <= 1e-9 * x.abs().max(y.abs())
        }
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

/// Runs `answer` on every line. It returns the kind of line, what was expected, and what came out.
fn check(name: &str, answer: impl Fn(&Value) -> (String, Value, Value) + Sync) {
    let all = golden(name);
    assert!(!all.is_empty(), "no lines for {name}");
    let next = AtomicUsize::new(0);
    let count: Mutex<BTreeMap<String, (usize, usize)>> = Mutex::default();
    let shown = AtomicUsize::new(0);
    let most = std::env::var("SHOW").ok().and_then(|n| n.parse().ok()).unwrap_or(5);
    std::thread::scope(|s| {
        for _ in 0..THREADS {
            s.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(l) = all.get(at) else { break };
                    let l: Value = serde_json::from_str(l).expect("a line of JSON");
                    let (kind, want, got) = answer(&l);
                    let ok = same(&want, &got);
                    let mut c = count.lock().expect("nobody panicked");
                    let c = c.entry(kind.clone()).or_default();
                    c.1 += 1;
                    if ok {
                        c.0 += 1;
                    } else if shown.fetch_add(1, Ordering::Relaxed) < most {
                        println!(
                            "--- {kind} {}\nversion 1: {}\nversion 2: {}\n",
                            js::cut(&l.to_string(), 600),
                            apart(&want, &got),
                            apart(&got, &want)
                        );
                    }
                }
            });
        }
    });
    let count = count.into_inner().expect("nobody panicked");
    let (good, of) = count.values().fold((0, 0), |a, c| (a.0 + c.0, a.1 + c.1));
    for (kind, (good, of)) in &count {
        println!("{kind}: {good} of {of} lines are equal");
    }
    assert_eq!(good, of, "{name}: {} of {of} lines differ", of - good);
}

/// The part around the first difference
fn apart(a: &Value, b: &Value) -> String {
    let (a, b) = (a.to_string(), b.to_string());
    let at = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
    let from = (0..=at.saturating_sub(150).min(a.len())).rev().find(|i| a.is_char_boundary(*i)).unwrap_or(0);
    js::cut(&a[from..], 500)
}

fn hash(s: impl AsRef<[u8]>) -> String {
    Sha256::digest(s).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

fn int(v: &Value) -> usize {
    v.as_u64().unwrap_or_default() as usize
}

/// Everything in a line behind the first `n`
fn rest(l: &Value, n: usize) -> Value {
    json!(l.as_array().map(|a| &a[n..]))
}

#[test]
#[ignore = "needs the recorded files"]
fn texts() {
    check("texts", |l| {
        let s = text(&l[0]);
        let n = int(&l[6]);
        let got = json!([
            words::words(s),
            words::code_words(s),
            words::keys(s),
            words::code_keys(s),
            words::tokens(s),
            n,
            js::cut(s, n),
            js::tame(s)
        ]);
        ("texts".into(), rest(l, 1), got)
    });
}

#[test]
#[ignore = "needs the recorded files"]
fn close() {
    check("close", |l| {
        let (a, b) = (text(&l[0]), text(&l[1]));
        if l[1].is_array() {
            ("groups".into(), rest(l, 1), json!([words::groups(a), words::stem(a)]))
        } else {
            ("close".into(), l[2].clone(), json!(words::close(a, b)))
        }
    });
}

/// Every regular expression of version 1, translated, on many texts
#[test]
#[ignore = "needs the recorded files"]
fn patterns() {
    let made: Mutex<BTreeMap<String, &'static fancy_regex::Regex>> = Mutex::default();
    check("patterns", |l| {
        let (pattern, flags, s) = (text(&l[1]), text(&l[2]), text(&l[3]));
        let re = *made
            .lock()
            .expect("nobody panicked")
            .entry(format!("{pattern}/{flags}"))
            .or_insert_with(|| Box::leak(Box::new(js::fancy(pattern, flags))));
        let unit = |at: usize| js::len(&s[..at]);
        // Without `g` only the first match counts.
        let most = if flags.contains('g') { usize::MAX } else { 1 };
        let found: Vec<Value> = re
            .captures_iter(s)
            .take(most)
            .map(|m| {
                let m = m.expect("a pattern that ends");
                let all = m.get(0).expect("the whole match");
                json!([unit(all.start()), unit(all.end()), (1..m.len()).map(|g| m.get(g).map(|g| g.as_str())).collect::<Vec<_>>()])
            })
            .collect();
        // The fast crate has to agree, where it can read the pattern.
        if !["(?=", "(?!", "(?<=", "(?<!", "\\1", "\\2", "\\3"].iter().any(|x| pattern.contains(x)) {
            let fast: Vec<Value> = js::re(pattern, flags)
                .captures_iter(s)
                .take(most)
                .map(|m| {
                    json!([
                        unit(m.get_match().start()),
                        unit(m.get_match().end()),
                        (1..m.len()).map(|g| m.get(g).map(|g| g.as_str())).collect::<Vec<_>>()
                    ])
                })
                .collect();
            if json!(fast) != json!(found) {
                return (format!("patterns of {}", text(&l[0])), l[4].clone(), json!({ "fast": fast }));
            }
        }
        (format!("patterns of {}", text(&l[0])), l[4].clone(), json!(found))
    });
}

#[test]
#[ignore = "needs the recorded files"]
fn all_dates() {
    check("dates", |l| {
        let s = text(&l[0]);
        if s == "now" {
            return ("today".into(), json!(1), json!(1));
        }
        let mut got: Vec<Value> = ["date", "time", "datetime", "month"].iter().map(|r| json!(dates::date_value(r, s))).collect();
        got.push(json!(dates::day(s)));
        got.extend(dates::DATE_FORMS.iter().map(|(_, form)| json!(form(s))));
        // Where version 1 returned nothing at all, version 2 returns an empty text.
        let want = l.as_array().map(|a| a[1..].iter().map(|v| if v.is_null() { json!("") } else { v.clone() }).collect::<Vec<_>>());
        ("dates".into(), json!(want), json!(got))
    });
}

#[test]
#[ignore = "needs the recorded files"]
fn commands() {
    check("say", |l| {
        let p = say::parse(text(&l[0]));
        let told = |name: &str| p.cmds.iter().map(|c: &Cmd| say::tell(c, name)).collect::<Vec<_>>();
        ("commands".into(), rest(l, 1), json!([{ "do": p.cmds, "next": p.next, "note": p.note }, told(""), told("Name")]))
    });
}

#[test]
#[ignore = "needs the recorded files"]
fn numbers() {
    check("numbers", |l| {
        let s = text(&l[0]);
        if l[1].is_boolean() {
            return ("most".into(), l[1].clone(), json!(compare::most(s)));
        }
        let number = |money| {
            let x = compare::number(s, money);
            if x.is_finite() { json!(x) } else { json!(js::number(x)) }
        };
        ("numbers".into(), rest(l, 1), json!([number(false), number(true)]))
    });
}

/// A recorded page. Some got signs that the recordings do not have, they lie next to the lines.
fn page(name: &str, odd: bool) -> Snap {
    let file = folder(if odd { "PACENOTE_GOLDEN" } else { "PACENOTE_PAGES" }).join(name);
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(file).expect("a recorded page")).expect("JSON");
    serde_json::from_value(if odd { v } else { v["snap"].take() }).expect("a page")
}

fn number_or_minus(n: Option<usize>) -> i64 {
    n.map_or(-1, |n| n as i64)
}

fn answer(what: &str, snap: &Snap, ask: &Value) -> Value {
    let o = outline(snap);
    let boxes: Vec<usize> = (0..snap.nodes.len()).filter(|i| snap.nodes[*i].k == Kind::Box).collect();
    match what {
        "outline" => {
            let info: Vec<Value> = o
                .info
                .iter()
                .map(|x| {
                    json!([
                        number_or_minus(x.item),
                        number_or_minus(x.list),
                        number_or_minus(x.region),
                        u8::from(x.top),
                        number_or_minus(x.section),
                        number_or_minus(x.inside)
                    ])
                })
                .collect();
            json!([hash(json!(info).to_string()), hash(json!(o.kids).to_string()), hash(json!(o.roots).to_string())])
        }
        "lines" => {
            let all = lines(&o);
            let short: Vec<Value> = all.iter().map(|l| json!([l.at, l.text, l.parts.iter().map(|p| p.1).collect::<Vec<_>>()])).collect();
            let pieces = |l: &pacenote::outline::Line| {
                (0..l.parts.len())
                    .map(|i| l.text[l.parts[i].0..l.parts.get(i + 1).map_or(l.text.len(), |p| p.0)].to_string())
                    .collect::<Vec<_>>()
            };
            let some: Vec<Value> = all.iter().filter(|l| l.parts.len() > 1).take(5).map(|l| json!([l.at, l.text, pieces(l)])).collect();
            json!([all.len(), hash(json!(short).to_string()), some])
        }
        "signs" => json!([hash(snap.nodes.iter().map(sign).collect::<Vec<_>>().join("\n")), signs(snap).len()]),
        "below" => {
            let all = |max| boxes.iter().map(|b| text_below(&o, *b, max)).collect::<Vec<_>>();
            json!([hash(all(400).join("\n")), hash(all(60).join("\n")), all(60).iter().take(3).collect::<Vec<_>>()])
        }
        "labels" => {
            let all: Vec<Vec<i64>> = boxes
                .iter()
                .filter(|b| snap.nodes[**b].r == "item")
                .map(|b| {
                    let list = |not| row_label(&o, *b, not).into_iter().map(|k| k as i64).collect::<Vec<_>>();
                    [list(o.kids[*b].first().copied()), vec![-1], list(None)].concat()
                })
                .collect();
            json!(hash(json!(all).to_string()))
        }
        "line" => json!(hash(snap.nodes.iter().filter(|n| n.k != Kind::Box).map(|n| line(n, 30, None)).collect::<Vec<_>>().join("\n"))),
        "notes" => {
            let before = ask["before"].as_str().map(|f| signs(&page(f, false)));
            let known: Option<HashSet<String>> = ask["known"].as_array().map(|k| k.iter().map(|k| text(k).to_string()).collect());
            let history: Vec<Past> = ask["history"].as_array().into_iter().flatten().map(past).collect();
            let n = notes(
                snap,
                &Ask {
                    goal: text(&ask["goal"]),
                    look: text(&ask["look"]),
                    history: &history,
                    before: before.as_ref(),
                    known: known.as_ref(),
                    budget: ask["budget"].as_f64(),
                    model: None,
                },
            );
            let mut chance: Vec<(u32, f64)> = n.chance.iter().map(|(i, c)| (*i, *c)).filter(|x| x.0 > 0).collect();
            chance.sort_by(|x, y| y.1.total_cmp(&x.1).then(x.0.cmp(&y.0)));
            chance.truncate(6);
            json!({ "text": n.text, "whole": n.whole, "shown": hash(json!(n.shown).to_string()), "tokens": n.tokens, "controls": n.controls, "seen": n.seen, "left": n.left, "chance": chance })
        }
        "changes" => json!(changes(&signs(&page(text(ask), false)), snap, 12).iter().map(|n| n.i).collect::<Vec<_>>()),
        "write" => {
            let keep: BTreeSet<usize> = ask.as_array().into_iter().flatten().map(int).collect();
            json!([write(&o, &keep, false, None), write(&o, &keep, true, None)])
        }
        "passages" => json!(read::passages(snap, text(&ask[0]), ask[1].as_f64().unwrap_or(900.0), text(&ask[2]))),
        _ => panic!("what is {what}?"),
    }
}

fn past(h: &Value) -> Past {
    Past {
        role: text(&h["role"]).into(),
        name: text(&h["name"]).into(),
        i: int(&h["i"]) as u32,
        value: text(&h["value"]).into(),
        kind: serde_json::from_value(h["kind"].clone()).ok(),
    }
}

/// All functions that work on whole pages. `ONLY=notes,passages` takes only these.
#[test]
#[ignore = "needs the recorded files"]
fn pages() {
    let only = std::env::var("ONLY").unwrap_or_default();
    check("pages", |l| {
        let (what, file, odd) = (text(&l[0]), text(&l[1]), l[2] == json!(true));
        if !only.is_empty() && !only.split(',').any(|x| x == what) {
            return ("left out".into(), json!(1), json!(1));
        }
        let snap = page(file, odd);
        if what != "seek" {
            return (what.to_string(), l[4].clone(), answer(what, &snap, &l[3]));
        }
        let chance = notes(&snap, &Ask { goal: text(&l[3]["goal"]), budget: Some(400.0), ..Ask::default() }).chance;
        let chance = Some(&chance).filter(|c| !c.is_empty());
        let got: Vec<Value> = (l[4].as_array().into_iter().flatten().enumerate())
            .map(|(k, x)| {
                json!([
                    x[0],
                    x[1],
                    seek::seek(&snap.nodes, text(&x[0]), chance.filter(|_| k % 2 == 1), text(&x[1])).map(|h| json!([h.i, h.twins]))
                ])
            })
            .collect();
        ("seek".into(), l[4].clone(), json!(got))
    });
}

#[test]
fn a_node_is_inside_itself() {
    let snap: Snap = serde_json::from_value(
        json!({ "nodes": [{ "k": "box", "p": -1, "r": "main" }, { "k": "text", "p": 0, "t": "a" }, { "k": "text", "p": -1, "t": "b" }] }),
    )
    .expect("a page");
    assert!(is_inside(&snap.nodes, 1, 0) && is_inside(&snap.nodes, 1, 1) && !is_inside(&snap.nodes, 2, 0));
}
