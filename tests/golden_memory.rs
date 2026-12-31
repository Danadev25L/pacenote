//! Do the guard and the memory of version 2 give the same answers as version 1?
//!
//! `make-memory.mjs` ran the JavaScript functions on recorded pages and on made-up cases and wrote down what
//! went in and what came out, one JSON line each. Here the Rust functions get the same, and every line is compared.
//!
//! ```text
//! PACENOTE_GOLDEN=<folder with the lines> PACENOTE_PAGES=<folder with the recorded pages> \
//!   cargo test --release --test golden_memory -- --ignored
//! ```
//!
//! The names of files are read from `/`, with `/home/ada` as home, so `HOME` has to say that when this runs.

use indexmap::IndexMap;
use pacenote::guard::{self, Aim, AskPerson, Guard, Rules, Secret};
use pacenote::place::{self, Spot};
use pacenote::session::{self, Way};
use pacenote::trail::{self, Act, Print, Recall, Route, Run, Trails, Var};
use pacenote::{Cmd, Node, Snap, Where, js};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const THREADS: usize = 4;

fn folder(name: &str) -> PathBuf {
    PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("say in {name} where the files are")))
}

/// The lines of all files whose name begins like this
fn golden(name: &str) -> Vec<String> {
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(folder("PACENOTE_GOLDEN")).expect("the folder").map(|f| f.expect("a file").path()).collect();
    let begin = format!("{name}.");
    files.retain(|f| f.extension().is_some_and(|e| e == "jsonl") && f.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&begin)));
    files.sort();
    files
        .iter()
        .flat_map(|f| std::fs::read_to_string(f).expect("a readable file").lines().map(str::to_string).collect::<Vec<_>>())
        .collect()
}

/// Runs `answer` on every line, compares, and says how many are equal
fn check(name: &str, answer: impl Fn(&str, &Value) -> Value + Sync) {
    let all = golden(name);
    assert!(!all.is_empty(), "no lines for {name}");
    let next = AtomicUsize::new(0);
    let count: Mutex<BTreeMap<String, (usize, usize)>> = Mutex::default();
    let most = std::env::var("SHOW").ok().and_then(|n| n.parse().ok()).unwrap_or(4);
    std::thread::scope(|s| {
        for _ in 0..THREADS {
            s.spawn(|| {
                while let Some(l) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let l: Value = serde_json::from_str(l).expect("a line of JSON");
                    let kind = l["f"].as_str().expect("a kind").to_string();
                    let got = answer(&kind, &l["in"]);
                    let ok = same(&usual(&l["out"]), &got);
                    let mut c = count.lock().expect("nobody panicked");
                    let c = c.entry(kind.clone()).or_default();
                    c.1 += 1;
                    c.0 += usize::from(ok);
                    if !ok && c.1 - c.0 <= most {
                        println!(
                            "--- {kind} {}\nversion 1: {}\nversion 2: {}\n",
                            js::cut(&l["in"].to_string(), 700),
                            apart(&l["out"], &got),
                            apart(&got, &l["out"])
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

/// Where version 1 had to shorten a remembered place, its keys stood in another order than usual. That is the only thing that may differ.
fn usual(v: &Value) -> Value {
    match v {
        Value::Array(l) => l.iter().map(usual).collect(),
        Value::Object(o) if o.contains_key("before") && o.contains_key("near") => {
            let keys = ["before", "after", "cutLeft", "cutRight", "shape", "near", "only"];
            assert!(o.keys().all(|k| keys.contains(&k.as_str())), "a new key: {v}");
            keys.iter().filter_map(|k| Some((k.to_string(), o.get(*k)?.clone()))).collect()
        }
        Value::Object(o) => o.iter().map(|(k, v)| (k.clone(), usual(v))).collect(),
        _ => v.clone(),
    }
}

/// Compared as text, because the order of the keys counts, too.
fn same(v1: &Value, v2: &Value) -> bool {
    let [v1, v2] = [v1, v2].map(Value::to_string);
    v1 == v2
}

/// The part around the first difference
fn apart(a: &Value, b: &Value) -> String {
    let (a, b) = (a.to_string(), b.to_string());
    let at = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
    let from = (0..=at.saturating_sub(150).min(a.len())).rev().find(|i| a.is_char_boundary(*i)).unwrap_or(0);
    js::cut(&a[from..], 500)
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

fn texts(v: &Value) -> Vec<String> {
    v.as_array().map(|l| l.iter().map(|x| text(x).to_string()).collect()).unwrap_or_default()
}

/// A recorded page
fn page(name: &str) -> Snap {
    let all = std::fs::read_to_string(folder("PACENOTE_PAGES").join(name)).expect("a recorded page");
    let all: Value = serde_json::from_str(&js::mend(&all)).expect("a page of JSON");
    serde_json::from_value(all["snap"].clone()).expect("a page")
}

/// Runs a small piece of async code that waits for nothing outside
fn now<T>(f: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread().build().expect("a runtime").block_on(f)
}

// ------------------------------------------------------------------ guard

fn secrets(v: &Value) -> Vec<Secret> {
    let one = |s: &Value| Secret { name: text(&s[0]).into(), value: text(&s[1]).into(), site: s[2].as_str().map(str::to_string) };
    v.as_array().map(|l| l.iter().map(one).collect()).unwrap_or_default()
}

fn guards() -> [Rules; 6] {
    let at = |start: &str| Rules { start: start.into(), ..Rules::default() };
    let only = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
    [
        Rules::default(),
        at("https://shop.com"),
        at("http://localhost:3000"),
        at("file:///tmp/a.html"),
        Rules { only: only(&["shop.com", "https://www.github.io/x", "localhost"]), ..Rules::default() },
        Rules { start: "shop.com".into(), only: only(&["", "co.uk"]), ..Rules::default() },
    ]
}

/// The guard on one command, with a person who says yes, no or nothing, or with nobody there
fn command(x: &Value) -> Value {
    let says = x["says"].as_bool();
    let person: AskPerson = Arc::new(move |_| Box::pin(async move { says }));
    let ask = (x["says"] != "nobody").then_some(person);
    let guard = Guard::new(Rules {
        allow: serde_json::from_value(x["allow"].clone()).expect("a rule"),
        ask,
        only: texts(&x["only"]),
        secrets: secrets(&x["secrets"]),
        start: text(&x["start"]).into(),
        goal: text(&x["goal"]).into(),
        how: text(&x["how"]).into(),
    });
    let cmd: Cmd = serde_json::from_value(x["cmd"].clone()).expect("a command");
    let aim = (!x["node"].is_null()).then(|| Aim {
        node: serde_json::from_value::<Node>(x["node"].clone()).expect("a node"),
        submit: text(&x["node"]["submit"]).into(),
        asks: text(&x["node"]["asks"]).into(),
        goes: x["node"]["goes"].as_str().map(str::to_string),
        whose: String::new(),
    });
    let no = now(guard.check(&cmd, aim.as_ref(), &Where { url: text(&x["url"]).into(), ..Where::default() }));
    json!([no.unwrap_or_default(), guard.asked()])
}

/// The fields of a page that the guard may change
fn fields(n: &Node) -> [(&'static str, Value); 8] {
    let t = |s: &str| if s.is_empty() { Value::Null } else { json!(s) };
    let o = if n.o.is_empty() { Value::Null } else { json!(n.o) };
    [("t", t(&n.t)), ("n", t(&n.n)), ("v", t(&n.v)), ("u", t(&n.u)), ("d", t(&n.d)), ("x", t(&n.x)), ("ph", t(&n.ph)), ("o", o)]
}

fn masked(x: &Value) -> Value {
    let mut snap = page(text(&x["page"]));
    for f in x["forged"].as_array().into_iter().flatten() {
        let Some(n) = f[0].as_u64().and_then(|k| snap.nodes.get_mut(k as usize)) else { continue };
        let to = text(&f[2]).to_string();
        match text(&f[1]) {
            "t" => n.t = to,
            "n" => n.n = to,
            _ => n.ph = to,
        }
    }
    let lines = texts(&x["lines"]);
    snap.lines = Some(lines.clone());
    let was = snap.clone();
    let guard = Guard::new(Rules { secrets: secrets(&x["secrets"]), ..Rules::default() });
    guard.mask(&mut snap);
    let mut changed = Vec::new();
    for (k, (a, b)) in was.nodes.iter().zip(&snap.nodes).enumerate() {
        for ((name, a), (_, b)) in fields(a).into_iter().zip(fields(b)) {
            if a != b {
                changed.push(json!([k, name, b]));
            }
        }
    }
    let now = snap.lines.unwrap_or_default();
    let lines: Vec<Value> = lines.iter().zip(&now).enumerate().filter(|(_, (a, b))| a != b).map(|(k, (_, b))| json!([k, b])).collect();
    json!([snap.title, changed, lines, guard.flagged()])
}

fn guard_answer(kind: &str, x: &Value) -> Value {
    match kind {
        "held" => json!(Guard::new(Rules { allow: serde_json::from_value(x.clone()).expect("a rule"), ..Rules::default() }).held()),
        "text" => {
            let g = Guard::new(Rules::default());
            let t = text(x);
            json!([guard::risky(t).unwrap_or_default(), guard::why(t), guard::wants_person(t), g.mark(t), g.flagged()])
        }
        "address" => {
            let (u, base) = (text(&x[0]), text(&x[1]));
            let host = guard::host(u);
            let no: Vec<_> = guards().into_iter().map(|o| Guard::new(o).address(u).unwrap_or_default()).collect();
            json!([
                host,
                guard::family(&host),
                guard::is_private(&host),
                guard::is_private(u),
                guard::whole(u),
                guard::lead(u, base).ok(),
                no
            ])
        }
        "family" => json!([guard::family(text(x)), guard::is_private(text(x))]),
        "hide" => {
            let secrets = secrets(&x[0]);
            let first = secrets[0].value.clone();
            let g = Guard::new(Rules { secrets, ..Rules::default() });
            let said = text(&x[1]);
            json!([g.hide(said), g.hide(&first), g.fill(&format!("a {{{{pass}}}}{{{{key}}}} {{{{pin}}}} {{{{ pass }}}} {{pass}} {said}"))])
        }
        "named" => json!(Guard::new(Rules { goal: text(&x[0]).into(), ..Rules::default() }).named(text(&x[1]))),
        "check" => command(x),
        "mask" => masked(x),
        "page" => {
            let mut found = Vec::new();
            for (k, n) in page(text(x)).nodes.iter().enumerate() {
                for (f, t) in [("t", &n.t), ("n", &n.n)] {
                    let (a, b) = (guard::risky(t), guard::wants_person(t));
                    if !t.is_empty() && (a.is_some() || b) {
                        found.push(json!([k, f, a.unwrap_or_default(), b]));
                    }
                }
            }
            json!(found)
        }
        _ => panic!("no answer for {kind}"),
    }
}

#[test]
#[ignore = "needs the recorded files"]
fn the_guard() {
    std::env::set_current_dir("/").expect("the root");
    check("guard", guard_answer);
}

#[test]
#[ignore = "needs the recorded files"]
fn the_guard_on_pages() {
    std::env::set_current_dir("/").expect("the root");
    check("guard-pages", guard_answer);
}

// ------------------------------------------------------------------ place

fn inputs(v: &Value) -> IndexMap<String, String> {
    v.as_array().into_iter().flatten().map(|x| (text(&x[0]).to_string(), text(&x[1]).to_string())).collect()
}

/// The recorded page with other texts at some places
fn changed(name: &str, list: &Value) -> Snap {
    let mut snap = page(name);
    for f in list.as_array().into_iter().flatten() {
        let Some(n) = f[0].as_u64().and_then(|k| snap.nodes.get_mut(k as usize)) else { continue };
        let to = text(&f[2]).to_string();
        match text(&f[1]) {
            "t" => n.t = to,
            "n" => n.n = to,
            "v" => n.v = to,
            _ => n.x = to,
        }
    }
    snap
}

fn spot(v: &Value) -> Option<Spot> {
    serde_json::from_value(v.clone()).expect("a place")
}

fn place_answer(kind: &str, x: &Value) -> Value {
    let goal = text(&x["goal"]);
    let values = inputs(&x["inputs"]);
    match kind {
        "remember" => {
            let old = spot(&x["old"]);
            let q = place::Asked { goal, inputs: Some(&values), data: x.get("data"), tag: text(&x["tag"]), old: old.as_ref() };
            json!(place::remember(&page(text(&x["page"])), text(&x["answer"]), q))
        }
        "reread" => {
            let at = spot(&x["at"]).expect("a place");
            json!(place::reread(&changed(text(&x["page"]), &x["changed"]), &at, goal, &values))
        }
        "shows" => json!(place::shows(spot(&x[0]).as_ref(), text(&x[1]))),
        _ => panic!("no answer for {kind}"),
    }
}

#[test]
#[ignore = "needs the recorded files"]
fn the_place() {
    check("place", place_answer);
}

// ------------------------------------------------------------------ trail

/// A memory of its own, in a folder that is never written
fn nowhere() -> Trails {
    Trails::new(&PathBuf::from("/nowhere"))
}

/// A list of names and values, in their order
fn pairs(l: &IndexMap<String, String>) -> Value {
    l.iter().map(|(k, v)| json!([k, v])).collect()
}

/// What was learned, without the day on which that was
fn learned(x: &Value) -> Value {
    let of = |v: &Value| v.as_str().unwrap_or("").to_string();
    let acts: Vec<Act> = serde_json::from_value(x["acts"].clone()).expect("a list of steps");
    let vars: Vec<Var> = serde_json::from_value(x["vars"].clone()).expect("a list of inputs");
    let snap = x["end"]["page"].as_str().map(page);
    let run = Run {
        goal: &of(&x["goal"]),
        start: &of(&x["start"]),
        acts: &acts,
        url: &of(&x["end"]["url"]),
        title: &of(&x["end"]["title"]),
        snap: snap.as_ref(),
        answers: x["answers"] == true,
        answer: &of(&x["answer"]),
        vars: &vars,
        cost: x["cost"].as_f64().unwrap_or(0.0),
        calls: x["calls"].as_u64().unwrap_or(0) as u32,
        ..Run::default()
    };
    let mut route = json!(nowhere().learn("shop.com", run));
    if let Some(r) = route.as_object_mut() {
        r.shift_remove("learned").expect("the day");
    }
    route
}

/// A website with a few ways: which one is it, and what does an AI have to be asked?
fn ways(x: &Value) -> Value {
    let t = nowhere();
    let host = "shop.com";
    let routes: Vec<Route> = serde_json::from_value(x["routes"].clone()).expect("a list of ways");
    t.change(host, |s| s.routes = routes);
    let said = text(&x["said"]);
    let hit = t.matches(host, said).map(|h| json!([h.route.goal, pairs(&h.inputs), h.safe]));
    let near: Vec<String> = t.near(host, said).into_iter().map(|r| r.goal).collect();
    let question = Mutex::new(String::new());
    let ask = |q: trail::Small| -> futures_util::future::BoxFuture<'_, pacenote::Result<Value>> {
        *question.lock().expect("nobody panicked") = q.text;
        Box::pin(async { Ok(x["answer"].clone()) })
    };
    let got = match now(t.recall(host, said, &ask)).expect("an answer") {
        Recall::Hit(h) => json!([h.route.goal, pairs(&h.inputs), h.safe]),
        Recall::Near(r) => json!([r.goal]),
        Recall::Nothing => Value::Null,
    };
    let also: Vec<_> = t.site(host).routes.into_iter().map(|r| r.also).collect();
    json!([hit, near, question.into_inner().expect("nobody panicked"), got, also])
}

fn trail_answer(kind: &str, x: &Value) -> Value {
    match kind {
        "address" => {
            let u = text(x);
            let local = trail::local(u);
            json!([trail::place(u), trail::path_of(u), local, trail::level(u), trail::level(&local), trail::slots(u)])
        }
        "fill" => json!([trail::fill_in(text(&x[0]), &inputs(&x[1])), trail::slots(text(&x[0]))]),
        "explained" => json!(trail::explained(text(&x[0]), text(&x[1]))),
        "begins" => {
            let route = Route { start: text(&x[0]).into(), ..Route::default() };
            let at = trail::begins(&route, &inputs(&x[1]), text(&x[2]), text(&x[3]));
            json!(at.map_or("", |here| if here { "here" } else { "start" }))
        }
        "fits" => trail::fits(text(&x[0]), text(&x[1]), &inputs(&x[2])).map_or(Value::Null, |l| pairs(&l)),
        "essence" => {
            let acts: Vec<Act> = serde_json::from_value(x[0].clone()).expect("a list of steps");
            trail::essence(&acts, x[1] == true).iter().map(|a| json!([a.cmd.text, a.slow])).collect()
        }
        "learn" => learned(x),
        "ways" => ways(x),
        "site" => Value::Null,
        "spot" => {
            let print: Print = serde_json::from_value(x["print"].clone()).expect("a description");
            let snap = changed(text(&x["page"]), &x["changed"]);
            let by = x["by"].as_u64().unwrap_or(0) as u32;
            json!(trail::spot(&print, &snap, &inputs(&x["inputs"]), by).map(|n| n.i))
        }
        _ => panic!("no answer for {kind}"),
    }
}

#[test]
#[ignore = "needs the recorded files"]
fn the_trail() {
    check("trail", trail_answer);
}

#[test]
#[ignore = "needs the recorded files"]
fn the_trail_on_pages() {
    check("trail-pages", trail_answer);
}

// ------------------------------------------------------------------ session

fn session_answer(kind: &str, x: &Value) -> Value {
    if kind == "choice" {
        let snap = page(text(&x["page"]));
        let node = snap.nodes.iter().find(|n| x["i"] == n.i).expect("a node");
        return json!(session::choice(&snap, text(&x["goal"]), node));
    }
    let route: Route = serde_json::from_value(x["route"].clone()).expect("a route");
    let inputs = inputs(&x["inputs"]);
    match kind {
        "steps" => json!(session::steps(&route, &inputs)),
        "take" => json!(session::objection(&route, &inputs).unwrap_or_default()),
        "arrived" => {
            let count = |k: &str| if x[k] == 1 { 1 } else { 0 };
            let way = Way { route, inputs, here: x["here"] == true, k: 0, healed: count("healed"), asked: count("asked") };
            let now = Where { url: text(&x["now"]["url"]).into(), title: text(&x["now"]["title"]).into(), ..Where::default() };
            json!(way.arrived(text(&x["start"]), &now))
        }
        _ => panic!("no such kind: {kind}"),
    }
}

#[test]
#[ignore = "needs the recorded files"]
fn the_session() {
    check("session", session_answer);
}

// ------------------------------------------------------------------ files

/// Version 2 writes the files of version 1 as they were. `PACENOTE_FILES` is a folder with them, at any depth.
///
/// To the last byte, with one exception, see `usual`.
#[test]
#[ignore = "needs files of version 1"]
fn the_files() {
    let copy = std::env::temp_dir().join(format!("pacenote-files-{}", std::process::id()));
    std::fs::create_dir_all(copy.join("sites")).expect("a folder");
    let (mut open, mut count, mut exact, mut routes) = (vec![folder("PACENOTE_FILES")], 0, 0, 0);
    while let Some(path) = open.pop() {
        if path.is_dir() {
            open.extend(std::fs::read_dir(&path).expect("the folder").map(|f| f.expect("a file").path()));
            continue;
        }
        let was = std::fs::read_to_string(&path).expect("a readable file");
        // Every file gets a memory of its own, because many are about the same website.
        let trails = Trails::new(&copy);
        let v1: Value = serde_json::from_str(&was).expect("JSON");
        let host = text(&v1["host"]).to_string();
        std::fs::write(trails.file(&host), &was).expect("a copy");
        routes += trails.site(&host).routes.len();
        trails.save(&host).expect("saved");
        let now = std::fs::read_to_string(trails.file(&host)).expect("a readable file");
        let v2: Value = serde_json::from_str(&now).expect("JSON");
        assert!(same(&usual(&v1), &v2), "{}: {}", path.display(), apart(&usual(&v1), &v2));
        exact += usize::from(now == was);
        count += 1;
    }
    std::fs::remove_dir_all(&copy).expect("our own folder");
    println!("files: {count} of {count} are equal, {exact} of them to the last byte, with {routes} routes");
    assert!(count > 0 && routes > 0);
}
