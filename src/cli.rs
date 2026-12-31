//! The command `pacenote`. The answer goes to stdout, everything else to stderr.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::agent::{Agent, Finished, Memory, Options, Strong};
use crate::ai::{Ai, AiOptions, Question, fast, has_ai, make_ai, strong};
use crate::args::{Given, Known, switch, text, usual};
use crate::batch::{Job, Many, batch};
use crate::engine::{Browser, Engine, Launch, Open, Say, find_chrome, find_lightpanda, has_lightpanda, install_lightpanda};
use crate::export::as_playwright;
use crate::guard::{Allow, Secret, host, is_private};
use crate::js;
use crate::login::{load_login, save_login, site_of};
use crate::mcp::{self, pattern, serve};
use crate::notes::{Ask, notes};
use crate::read::passages;
use crate::session::{Event, On};
use crate::setup::{Connect, connect};
use crate::term::{color, count, dim, person, print, question, say};
use crate::trace::{Trace, report};
use crate::trail::{Route, Site, Trails, fill_in, home};
use crate::types::{Error, Snap, Where};

fn help() -> String {
    format!(
        r#"Pacenote, a web navigator for AI

  pacenote "<task>" --start <address>    does a task on the web and prints the answer
  pacenote notes <address> [words]       shows what an AI would see of a page
  pacenote read <address> "<question>"   the part of a page that is about a question
  pacenote batch <file>                  many tasks: one per line, or lines of JSON {{"task", "start"}}
  pacenote mcp                           for Claude Code, Codex, Cursor and other AI programs
  pacenote setup [program ...]           connects Pacenote with these programs on this computer
           setup --print                 only shows how to do it by hand
           setup --remove                takes it out again
  pacenote routes                        what it remembers
           routes <site> <number>        one way, step by step   (--playwright prints it as a script)
           routes forget <site> [number]
  pacenote login <address>               sign in once by hand, in a Chrome window
  pacenote install                       fetches the browser Lightpanda now instead of later
  pacenote doctor                        is everything ready?

Options
  --start <address>      where to begin
  --browser <name>       lightpanda (default) or chrome
  --show                 with chrome: shows the window
  --model <name>         the AI for normal steps       ({})
  --strong <name>        the AI for hard moments       ({}, or: none)
                         also openai:<model>, gemini:<model>, openrouter:<model>, ollama:<model>, custom:<model>
  --only <sites>         websites it may visit, with commas between them
  --secret <name=VAR>    a password from an environment variable. The AI only ever sees {{{{name}}}}.
                         name=VAR@shop.com ties it to one website. With mcp it has to be
  --yes                  may pay, delete, send and upload files without asking. With setup: does not ask
  --npx                  with setup: the programs start it with npx, not from where it is now
  --schema <file>        a JSON schema; the answer then is JSON
  --report <file>        writes a replay of everything as one HTML file
  --json                 prints the whole result as JSON
  --steps <n>            gives up after n rounds       (40)
  --max-cost <dollars>   stops when this is used up
  --budget <tokens>      size of the notes per page    (1000)
  --parallel <n>         for batch                     (4)
  --no-memory            does not use or keep any routes
  --no-check             skips the second look at the result
  --no-login             does not use a saved sign-in
  --quiet                prints only the answer

Made by Dana Bestun, https://github.com/Danadev25L/pacenote
"#,
        fast(),
        strong()
    )
}

/// The commands. Anything else is a task.
const WORDS: [&str; 11] = ["run", "notes", "read", "batch", "mcp", "setup", "routes", "login", "install", "doctor", "help"];

const OPTIONS: [Known; 25] = [
    text("start", Some('s')),
    text("browser", Some('b')),
    text("model", Some('m')),
    text("strong", None),
    text("only", None),
    text("secret", None),
    text("schema", None),
    text("report", Some('r')),
    text("steps", None),
    text("max-cost", None),
    text("budget", None),
    text("parallel", Some('p')),
    switch("show", None),
    switch("yes", Some('y')),
    switch("json", None),
    usual("memory"),
    usual("check"),
    usual("login"),
    switch("quiet", Some('q')),
    switch("playwright", None),
    switch("print", None),
    switch("remove", None),
    switch("npx", None),
    switch("help", Some('h')),
    switch("version", Some('v')),
];

/// The browser with this name
fn engine(v: &Given) -> Result<Option<Engine>, Fail> {
    Ok(v.text("browser").map(str::parse).transpose()?)
}

/// Why a command has ended early
enum Fail {
    /// It was used in a wrong way.
    Usage(String),
    Other(Error),
}

impl From<Error> for Fail {
    fn from(e: Error) -> Self {
        Fail::Other(e)
    }
}

impl From<String> for Fail {
    /// What is wrong with an option
    fn from(text: String) -> Self {
        Fail::Usage(text)
    }
}

fn usage<T>(text: impl Into<String>) -> Result<T, Fail> {
    Err(Fail::Usage(text.into()))
}

fn read_text(file: &str) -> Result<String, Fail> {
    let mut all = Vec::new();
    let read = if file == "-" { io::stdin().read_to_end(&mut all).map(|_| all) } else { std::fs::read(file) };
    read.map(|b| String::from_utf8_lossy(&b).into_owned()).or_else(|e| usage(format!("cannot read {file}: {e}")))
}

fn read_data(file: &str) -> Result<Value, Fail> {
    serde_json::from_str(&js::mend(&read_text(file)?)).or_else(|e| usage(format!("{file} is not valid JSON: {e}")))
}

fn write_file(file: &str, text: &str) -> Result<(), Fail> {
    std::fs::write(file, text).map_err(|e| Fail::Other(Error::new(format!("cannot write {file}: {e}"))))
}

fn ai(name: &str) -> Arc<dyn Ai> {
    make_ai(name, AiOptions::default())
}

/// `name=VARIABLE` or `name=VARIABLE@shop.com`
fn secret(said: &str) -> Result<Secret, Fail> {
    static FORM: LazyLock<Regex> = LazyLock::new(|| js::re(r"^(\w+)=(\w+)(?:@(.+))?$", ""));
    let Some(m) = FORM.captures(said) else {
        return usage(format!(
            "--secret wants name=VARIABLE, not \"{said}\". The value itself belongs in the environment, where nobody sees it."
        ));
    };
    let value = std::env::var(&m[2]).unwrap_or_default();
    if value.is_empty() {
        return usage(format!("The environment variable {} is empty.", &m[2]));
    }
    if js::len(&value) < 4 {
        let text = format!("The secret {} is shorter than 4 characters. The AI sees it if a page shows it in the middle of a text.", &m[1]);
        say(&color(33, &text));
    }
    Ok(Secret { name: m[1].to_string(), value, site: m.get(3).map(|s| s.as_str().to_string()) })
}

/// What a task needs, from the command line
fn options(v: &Given) -> Result<Options, Fail> {
    let mut secrets: Vec<Secret> = Vec::new();
    for said in v.all("secret") {
        let new = secret(said)?;
        match secrets.iter_mut().find(|s| s.name == new.name) {
            Some(old) => *old = new,
            None => secrets.push(new),
        }
    }
    let only = v.all("only").iter().flat_map(|x| x.split(',')).map(js::trim).filter(|x| !x.is_empty());
    Ok(Options {
        ai: v.text("model").map(ai),
        strong: match v.text("strong") {
            None => Strong::Usual,
            Some("none") => Strong::Off,
            Some(name) => Strong::Given(ai(name)),
        },
        only: only.map(str::to_string).collect(),
        secrets,
        budget: v.number("budget")?,
        max_steps: v.number("steps")?.map(|n| n.ceil() as u32),
        max_cost: v.number("max-cost")?,
        trails: if v.on("memory") { Memory::Usual } else { Memory::Off },
        unchecked: !v.on("check"),
        schema: v.text("schema").map(read_data).transpose()?,
        allow: match v.on("yes") {
            true => Allow::All,
            false if person() => Allow::Ask,
            false => Allow::None,
        },
        ..Options::default()
    })
}

fn launch(v: &Given) -> Result<Launch, Fail> {
    Ok(Launch { browser: engine(v)?, show: v.on("show"), say: Some(Arc::new(say)), ..Launch::default() })
}

/// A saved sign-in for the start page. The agent then stays on that site unless told otherwise.
fn sign_in(o: &mut Options, v: &Given, start: &str) {
    o.start = start.to_string();
    o.state = v.on("login").then_some(start).and_then(load_login);
    if o.state.is_some() && o.only.is_empty() {
        o.only = site_of(start).split(':').take(1).map(str::to_string).collect();
    }
}

/// Shows what is going on.
fn follow(v: &Given) -> Option<On> {
    if v.on("quiet") {
        return None;
    }
    Some(Arc::new(|e| match e {
        Event::Open { url } => say(&dim(&format!("open {url}"))),
        Event::Act { ok: false, text, .. } => say(&format!("  {} {text}", color(31, "✕"))),
        Event::Act { idle: true, text, .. } => say(&format!("  {} {text}", color(33, "!"))),
        Event::Act { text, .. } => say(&format!("  {} {text}", color(32, "·"))),
        Event::Info { text } => say(&dim(&format!("  {text}"))),
        _ => {}
    }))
}

fn money(cost: f64) -> String {
    if cost > 0.0 { format!(", ${}", js::fixed(cost, if cost < 0.01 { 4 } else { 2 })) } else { String::new() }
}

/// 1234567 as 1,234,567
fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let gap = |k: usize| k > 0 && (digits.len() - k).is_multiple_of(3);
    digits.char_indices().flat_map(|(k, c)| [gap(k).then_some(','), Some(c)]).flatten().collect()
}

fn summary(r: &Finished) -> String {
    let known = if r.known { ", the way was known" } else { "" };
    format!(
        "{} s, {}, {} tokens{}{known}",
        js::fixed(r.ms as f64 / 1000.0, 1),
        count(r.spent.calls as usize, "AI call"),
        thousands(r.spent.input + r.spent.output),
        money(r.spent.cost)
    )
}

/// The first Ctrl+C ends the task in an orderly way, the second one everything.
fn stop_on_ctrl_c() -> CancellationToken {
    let stop = CancellationToken::new();
    let signal = stop.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            say("Stopping…");
            stop.cancel();
        }
        if tokio::signal::ctrl_c().await.is_ok() {
            std::process::exit(130);
        }
    });
    signal
}

/// Asks the person in front of this if something risky may be done.
pub async fn may(q: crate::guard::Question) -> Option<bool> {
    let text = format!("{} {} on {}. This {}. Allow it? [y/N] ", color(33, "?"), q.what, host(&q.url), q.why);
    Some(matches!(question(text).await.to_lowercase().as_str(), "y" | "yes"))
}

/// Lets the agent ask the person in front of this.
fn ask(o: &mut Options) {
    o.confirm = Some(Arc::new(|q| Box::pin(may(q))));
    o.answer = Some(Arc::new(|q| Box::pin(async move { Some(question(format!("{} {q}\n  ", color(33, "?"))).await) })));
}

async fn task(goal: &str, v: &Given) -> Result<i32, Fail> {
    if goal.is_empty() {
        return usage("Which task? For example: pacenote \"What is the cheapest travel book?\" --start books.toscrape.com");
    }
    let Some(start) = v.text("start") else { return usage("Where should it begin? Add --start <address>.") };
    let mut o = options(v)?;
    if person() {
        ask(&mut o);
    }
    o.signal = Some(stop_on_ctrl_c());
    let free = o.only.is_empty();
    sign_in(&mut o, v, start);
    if o.state.is_some() && !v.on("quiet") {
        let stays = if free { " It stays on this site; --only allows others." } else { "" };
        say(&dim(&format!("Signed in on {} as saved.{stays}", site_of(start))));
    }
    let browser = Browser::launch(launch(v)?).await?;
    let r = Agent::new(Options { browser: Some(browser.clone()), on: follow(v), ..o }).run(goal).await;
    browser.close().await;
    let r = r?;
    if v.on("json") {
        print(&js::json(&serde_json::to_value(&r).unwrap_or_default(), "  "));
    } else if !r.ok {
        say(&color(31, &format!("Not done: {}", r.why)));
    } else if let Some(data) = &r.data {
        print(&js::json(data, "  "));
    } else {
        print(if r.answer.is_empty() { "Done." } else { &r.answer });
    }
    if !v.on("quiet") {
        say(&dim(&summary(&r)));
    }
    // After the answer, so that it is not lost if the file cannot be written.
    if let Some(file) = v.text("report") {
        write_file(file, &report(std::slice::from_ref(&r.trace), ""))?;
        if !v.on("quiet") {
            say(&dim(&format!("Replay: {file}")));
        }
    }
    Ok(if r.ok { 0 } else { 1 })
}

/// The tasks of a file: a JSON list, or one per line
fn tasks(text: &str) -> serde_json::Result<Vec<Value>> {
    if text.starts_with('[') {
        return serde_json::from_str(&js::mend(text));
    }
    let lines = text.split('\n').map(js::trim).filter(|l| !l.is_empty());
    lines.map(|l| if l.starts_with('{') { serde_json::from_str(&js::mend(l)) } else { Ok(json!({ "task": l })) }).collect()
}

/// One line of the result of a batch
fn line(job: &Job, r: &Finished) -> String {
    let mut line = json!({ "task": job.task, "start": job.o.start, "ok": r.ok });
    line["answer"] = r.data.clone().filter(|d| !d.is_null()).unwrap_or_else(|| r.answer.clone().into());
    if !r.why.is_empty() {
        line["why"] = r.why.clone().into();
    }
    line["url"] = r.url.clone().into();
    line["ms"] = r.ms.into();
    line["known"] = r.known.into();
    line["cost"] = js::fixed(r.spent.cost, 5).parse::<f64>().unwrap_or_default().into();
    js::json(&line, "")
}

async fn many(file: &str, v: &Given) -> Result<i32, Fail> {
    if file.is_empty() {
        return usage("Which file? One task per line, or lines of JSON such as {\"task\": \"...\", \"start\": \"...\"}");
    }
    let all = tasks(js::trim(&read_text(file)?)).or_else(|e| usage(format!("{file}: {e}")))?;
    let o = Options { allow: if v.on("yes") { Allow::All } else { Allow::None }, ..options(v)? };
    let mut jobs = Vec::new();
    for (k, one) in all.iter().enumerate() {
        let task = one["task"].as_str().unwrap_or("");
        let start = one["start"].as_str().or(v.text("start")).unwrap_or("");
        if task.is_empty() || start.is_empty() {
            let what = if task.is_empty() { "text" } else { "start address. Add \"start\" to it, or --start for all" };
            return usage(format!("Task {} has no {what}.", k + 1));
        }
        let mut o = o.clone();
        sign_in(&mut o, v, start);
        jobs.push(Job { task: task.to_string(), o });
    }
    let parallel = v.number("parallel")?.map_or(4, |n| n as usize);
    let jobs = Arc::new(jobs);
    let (t0, quiet, n, known) = (Instant::now(), v.on("quiet"), AtomicUsize::new(0), jobs.clone());
    let done = move |at: usize, r: &Finished| {
        let n = n.fetch_add(1, Ordering::Relaxed) + 1;
        print(&line(&known[at], r));
        if !quiet {
            let sign = if r.ok { color(32, "✓") } else { color(31, "✕") };
            say(&format!("{} {sign} {} {}", dim(&format!("{n}/{}", known.len())), js::slice(&known[at].task, 0, 90), dim(&summary(r))));
        }
    };
    let trails = if v.on("memory") { Memory::Usual } else { Memory::Off };
    let all = batch(&jobs, Many { parallel, browser: None, engine: engine(v)?, trails, done: Some(Arc::new(done)) }).await?;
    if let Some(file) = v.text("report") {
        // A task that could not even begin has nothing to show.
        let runs: Vec<Trace> = all.iter().map(|r| r.trace.clone()).filter(|t| !t.began.is_empty()).collect();
        write_file(file, &report(&runs, &format!("{} tasks", all.len())))?;
    }
    let good = all.iter().filter(|r| r.ok).count();
    if !quiet {
        let cost = money(all.iter().map(|r| r.spent.cost).sum());
        say(&dim(&format!("{good} of {} done in {} s{cost}", all.len(), js::fixed(t0.elapsed().as_secs_f64(), 1))));
    }
    Ok(if good == all.len() { 0 } else { 1 })
}

/// Opens one page and reads it.
async fn visit(address: &str, v: &Given) -> Result<(Snap, Where), Fail> {
    if address.is_empty() {
        return usage("Which address?");
    }
    let browser = Browser::launch(launch(v)?).await?;
    let look = async {
        let state = v.on("login").then_some(address).and_then(load_login);
        let page = browser.new_page(Open { state, ..Open::default() }).await?;
        let here = page.goto(address).await?;
        Ok((page.index().await?, here))
    };
    let r: Result<_, Error> = look.await;
    browser.close().await;
    let (snap, here) = r?;
    if !here.wall.is_empty() {
        say(&color(33, &format!("The site asks visitors to prove they are human ({}).", here.wall)));
    }
    Ok((snap, here))
}

async fn show_notes(v: &Given) -> Result<i32, Fail> {
    let budget = v.number("budget")?;
    let (snap, here) = visit(v.word(0), v).await?;
    let n = notes(&snap, &Ask { goal: &v.words(1), budget, ..Ask::default() });
    if v.on("json") {
        let all = json!({ "url": here.url, "title": here.title, "text": n.text, "whole": n.whole, "tokens": n.tokens, "controls": n.controls, "left": n.left });
        print(&js::json(&all, "  "));
        return Ok(0);
    }
    let short = if n.whole { "" } else { " (shortened)" };
    let left = if n.left.is_empty() { String::new() } else { format!("\nNot shown: {}", n.left) };
    let size = dim(&format!("{} of {} controls, about {} tokens", n.seen, n.controls, n.tokens));
    print(&format!("PAGE: {} ({}){short}\n{}{left}\n{size}", here.title, here.url, n.text));
    Ok(0)
}

async fn show_text(v: &Given) -> Result<i32, Fail> {
    if v.word(1).is_empty() {
        return usage("What do you want to know? pacenote read <address> \"<question>\"");
    }
    let budget = v.number("budget")?.unwrap_or(800.0);
    let (snap, _) = visit(v.word(0), v).await?;
    print(&passages(&snap, &v.words(1), budget, ""));
    Ok(0)
}

/// Everything that is remembered, one file per website
fn sites() -> Result<Vec<Site>, Fail> {
    let Ok(folder) = std::fs::read_dir(home().join("sites")) else { return Ok(Vec::new()) };
    let mut files: Vec<PathBuf> = folder.flatten().map(|f| f.path()).filter(|f| f.extension().is_some_and(|e| e == "json")).collect();
    files.sort();
    let read = |f: &PathBuf| -> Result<Site, Error> {
        let text = std::fs::read_to_string(f).map_err(|e| Error::new(format!("cannot read {}: {e}", f.display())))?;
        serde_json::from_str(&js::mend(&text)).map_err(|e| Error::new(format!("{} is not valid JSON: {e}", f.display())))
    };
    Ok(files.iter().map(read).collect::<Result<_, _>>()?)
}

fn in_words(route: &Route) -> String {
    let line = |(k, s): (usize, &crate::trail::Step)| {
        let who = match () {
            () if s.choose => "   (the AI decides this one each time)",
            () if !s.part.is_empty() => "   (the AI decides this one if the task asks for something else)",
            () if s.maybe => "   (only if it is there)",
            () => "",
        };
        format!("  {}. {}{who}", k + 1, pattern(s))
    };
    route.steps.iter().enumerate().map(line).collect::<Vec<_>>().join("\n")
}

/// One way, step by step
fn describe(r: &Route) -> String {
    let first = format!("The first time took {}{}.", count(r.first.calls as usize, "AI call"), money(r.first.cost));
    let end = dim(&format!("  learned {}, used {}. {first}", r.learned, count(r.uses as usize, "time")));
    format!("{}\n  0. opened {}\n{}\n{end}\n", r.goal, fill_in(&r.start, &r.inputs), in_words(r))
}

fn list_routes(all: &[Site]) {
    if all.iter().all(|s| s.routes.is_empty()) {
        return print("Nothing yet. Every task that goes well is remembered.");
    }
    for s in all.iter().filter(|s| !s.routes.is_empty()) {
        print(&s.host);
        for (k, r) in s.routes.iter().enumerate() {
            let reads = if r.at.is_some() { ", reads the answer by itself" } else { "" };
            let facts = format!("{}{reads}, used {}, learned {}", count(r.steps.len(), "step"), count(r.uses as usize, "time"), r.learned);
            print(&format!("  {}  {}   {}", k + 1, r.goal, dim(&facts)));
        }
    }
}

fn routes(v: &Given) -> Result<i32, Fail> {
    let all = sites()?;
    if v.word(0).is_empty() {
        list_routes(&all);
        return Ok(0);
    }
    let forget = v.word(0) == "forget";
    let (at, nr) = if forget { (v.word(1), v.word(2)) } else { (v.word(0), v.word(1)) };
    if at.is_empty() {
        return usage("Forget the ways of which website? For example: pacenote routes forget shop.com");
    }
    let named = |s: &&Site| s.host == at || s.host == host(&format!("https://{at}"));
    let Some(found) = all.iter().find(named) else { return usage(format!("Nothing is remembered about \"{at}\".")) };
    let trails = Trails::default();
    let site = trails.site(&found.host);
    let one = nr.parse::<usize>().ok().filter(|n| *n > 0);
    let list: Vec<&Route> = match one {
        Some(n) => site.routes.get(n - 1).into_iter().collect(),
        None => site.routes.iter().collect(),
    };
    if forget {
        list.iter().for_each(|r| trails.forget(&site.host, r));
        trails.save(&site.host)?;
        print(&format!("Forgot {} on {}.", count(list.len(), "way"), site.host));
        return Ok(0);
    }
    if list.is_empty() {
        return usage(format!("There is no number {nr}."));
    }
    let scheme = if is_private(site.host.split(':').next().unwrap_or("")) { "http" } else { "https" };
    for r in list {
        print(&if v.on("playwright") { as_playwright(r, &format!("{scheme}://{}", site.host)) } else { describe(r) });
    }
    Ok(0)
}

async fn login(address: &str) -> Result<i32, Fail> {
    if address.is_empty() {
        return usage("Which address? For example: pacenote login github.com");
    }
    if !person() {
        return usage("A person has to sign in, so this only works in a terminal.");
    }
    let browser = Browser::launch(Launch { browser: Some(Engine::Chrome), show: true, ..Launch::default() }).await?;
    let work = async {
        let page = browser.new_page(Open::default()).await?;
        page.goto(address).await?;
        say(&format!("A Chrome window is open. Sign in there. {}", color(1, "Then press Enter here.")));
        question(String::new()).await;
        save_login(address, &page.save_state().await?)
    };
    let saved = work.await;
    browser.close().await;
    let site = site_of(address);
    if saved?.cookies == 0 {
        say(&format!("The site {site} has set no cookies, so there is nothing to save."));
        return Ok(1);
    }
    say(&format!("Saved for {site} on this computer only. Tasks that start there now begin signed in."));
    Ok(0)
}

async fn setup(v: &Given) -> Result<i32, Fail> {
    let say: Say = if v.on("print") { Arc::new(print) } else { Arc::new(say) };
    let r = connect(Connect {
        name: "pacenote".to_string(),
        title: "Pacenote".to_string(),
        only: v.rest.clone(),
        print: v.on("print"),
        remove: v.on("remove"),
        yes: v.on("yes"),
        npx: v.on("npx"),
        browser: true,
        say: Some(say),
        ask: if person() { Some(Arc::new(|text| Box::pin(question(text)))) } else { None },
        example: "use pacenote to find the cheapest travel book on books.toscrape.com".to_string(),
        ..Connect::default()
    });
    // It only fails if there is no program of that name.
    let done = r.await.or_else(|e| usage(e.text))?;
    Ok(if done.ok { 0 } else { 1 })
}

/// What a browser says about its version, or why it does not start here. Some builds need newer system libraries than a computer has.
async fn version_of(at: &Path) -> Result<String, String> {
    let run = tokio::process::Command::new(at).arg("version").stdin(Stdio::null()).kill_on_drop(true).output();
    let run = tokio::time::timeout(Duration::from_secs(10), run).await.map_err(|_| "it did not answer within 10 seconds".to_string())?;
    let run = run.map_err(|e| e.to_string())?;
    let text = |bytes: &[u8]| js::trim(&String::from_utf8_lossy(bytes)).to_string();
    if run.status.success() {
        return Ok(text(&run.stdout));
    }
    let last = text(&run.stderr).rsplit('\n').next().unwrap_or_default().to_string();
    Err(if last.is_empty() { format!("it ended with {}", ending(run.status)) } else { last })
}

/// The number a program ended with, or the name of the signal that stopped it.
fn ending(status: ExitStatus) -> String {
    let text = status.to_string();
    let signal = text.split_once('(').and_then(|(_, rest)| rest.split_once(')')).map(|(name, _)| name.to_string());
    status.code().map(|code| code.to_string()).or(signal).unwrap_or(text)
}

/// One thing that `doctor` has looked at: is it good, bad, or just so?
pub type Line = (Option<bool>, String);

/// What `doctor` says about the browsers. `later` tells how Lightpanda comes if it is missing, `only` what Chrome is needed for.
pub async fn browsers(later: &str, only: &str) -> Vec<Line> {
    let (lightpanda, chrome) = (find_lightpanda(), find_chrome());
    let first = match &lightpanda {
        Some(at) => match version_of(at).await {
            Ok(version) => (Some(true), format!("Lightpanda {version} at {}", at.display())),
            Err(why) => {
                let instead = if chrome.is_some() { "\n  So Chrome does the work" } else { "" };
                let text = format!("Lightpanda at {} does not start: {}{instead}", at.display(), js::slice(&why, 0, 300));
                (Some(chrome.is_some()), text)
            }
        },
        None if !has_lightpanda() => {
            (Some(chrome.is_some()), "There is no Lightpanda for this kind of computer, so Chrome does the work".to_string())
        }
        // Nothing is wrong: it comes by itself.
        None => (None, format!("Lightpanda is not here yet. {later}")),
    };
    let place = match chrome {
        Some(at) => format!("at {}", at.display()),
        None if has_lightpanda() => format!("is not installed; only needed for {only}"),
        None => "is not installed, and here it is needed".to_string(),
    };
    vec![first, (None, format!("Chrome {place}"))]
}

/// Prints one line of `doctor`, and gives back if it is fine.
pub fn tell((good, text): &Line) -> bool {
    let sign = good.map_or(" ", |good| if good { "✓" } else { "✕" });
    print(&format!("{sign} {text}"));
    *good != Some(false)
}

/// Does the AI answer?
async fn brain() -> Line {
    if !has_ai() {
        let ways = "Sign in with `ant auth login`, or set ANTHROPIC_API_KEY, or install Claude Code, or use --model ollama:<name>";
        return (Some(false), format!("No AI yet. {ways}"));
    }
    let (name, t0) = (fast(), Instant::now());
    let q = Question { system: "Answer with one word.".to_string(), text: "Say: ready".to_string(), ..Question::default() };
    match ai(&name).ask(q).await {
        Ok(a) => (Some(true), format!("{name} answers ({}, {} ms)", js::slice(js::trim(&a.text), 0, 20), t0.elapsed().as_millis())),
        Err(e) => (Some(false), format!("{name}: {e}")),
    }
}

async fn doctor() -> i32 {
    let mut ok = true;
    for line in browsers("It comes with the first task, or now with: pacenote install", "`login` and `--browser chrome`").await {
        ok &= tell(&line);
    }
    ok &= tell(&brain().await);
    tell(&(None, format!("Memory: {}", home().display())));
    if ok { 0 } else { 1 }
}

/// Serves another AI program until it hangs up.
async fn mcp(v: &Given) -> Result<i32, Fail> {
    let o = options(v)?;
    serve(mcp::Options {
        engine: engine(v)?,
        budget: o.budget,
        trails: o.trails,
        only: o.only,
        secrets: o.secrets,
        yes: v.on("yes"),
        ai: o.ai,
        strong: o.strong,
        report: v.text("report").map(PathBuf::from),
        state: if v.on("login") { Some(Arc::new(load_login)) } else { None },
        say: Some(Arc::new(say)),
        ..mcp::Options::default()
    })
    .await;
    Ok(0)
}

async fn run(word: &str, v: &Given) -> Result<i32, Fail> {
    match word {
        "batch" => many(v.word(0), v).await,
        "notes" => show_notes(v).await,
        "read" => show_text(v).await,
        "mcp" => mcp(v).await,
        "setup" => setup(v).await,
        "routes" => routes(v),
        "login" => login(v.word(0)).await,
        "install" => {
            print(&install_lightpanda(Some(Arc::new(say))).await?.display().to_string());
            Ok(0)
        }
        "doctor" => Ok(doctor().await),
        _ => task(&v.words(0), v).await,
    }
}

/// Does what the arguments say. Returns the exit code: 0 if it went well, 1 if not, 2 if it was used in a wrong way.
pub async fn main(args: Vec<String>) -> i32 {
    let mut v = match Given::read(args, &OPTIONS) {
        Ok(v) => v,
        Err(e) => {
            say(&format!("{e}\nSee: pacenote --help"));
            return 2;
        }
    };
    if v.on("version") {
        print(env!("CARGO_PKG_VERSION"));
        return 0;
    }
    let word = match v.rest.first() {
        Some(first) if WORDS.contains(&first.as_str()) => v.rest.remove(0),
        Some(_) => "run".to_string(),
        None => "help".to_string(),
    };
    if v.on("help") || word == "help" {
        print(&help());
        return 0;
    }
    match run(&word, &v).await {
        Ok(code) => code,
        Err(Fail::Usage(text)) => {
            say(&color(31, &text));
            2
        }
        Err(Fail::Other(e)) => {
            say(&color(31, &e.text));
            1
        }
    }
}
