//! The MCP server as another AI program sees it: the program itself, with lines of JSON through its pipes.
//! That a killed program leaves no browser behind is tested in `open.rs`.

mod fake;
mod site;

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fake::{FakeAi, Say, has, lacks, numbers};
use pacenote::agent::Memory;
use pacenote::engine::Browser;
use pacenote::mcp::{Options, Server};
use pacenote::protocol::{Call, PATIENCE, Peer, Tools};
use regex::Regex;
use serde_json::{Value, json};
use site::Site;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

/// A website, a stand-in for an AI company and a folder for the memory, new for every test
struct Stage {
    site: Site,
    brain: FakeAi,
    script: Arc<Mutex<VecDeque<&'static str>>>,
    dir: PathBuf,
}

impl Stage {
    async fn new() -> Stage {
        static N: AtomicUsize = AtomicUsize::new(0);
        let name = format!("pacenote-mcp-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
        let script: Arc<Mutex<VecDeque<&'static str>>> = Arc::default();
        let lines = script.clone();
        let brain = FakeAi::new(move |q| {
            for (begin, said) in [
                ("You check", r#"{"done":true,"missing":""}"#),
                ("You turn one", r#"{"inputs":[],"answer":false}"#),
                ("Put the result", r#"{"who":"Bo"}"#),
            ] {
                if q.system.starts_with(begin) {
                    return said.into();
                }
            }
            match lines.lock().unwrap().pop_front() {
                Some(line) => numbers(line, &q.text).into(),
                None => Say::Error(404, "not_found_error", "the script is over".into()),
            }
        });
        Stage { site: Site::start().await, brain: brain.await, script, dir: std::env::temp_dir().join(name) }
    }

    fn at(&self, path: &str) -> String {
        format!("{}{path}", self.site.url)
    }

    async fn program(&self) -> Program {
        self.program_with(None, &[]).await
    }

    /// Another AI program. `person` is what its person says to every question. Without one it cannot ask anybody.
    async fn program_with(&self, person: Option<bool>, args: &[&str]) -> Program {
        let engine = site::engine().to_string();
        let child = Command::new(env!("CARGO_BIN_EXE_pacenote"))
            .args(["mcp", "--browser", &engine, "--model", "custom:fake", "--strong", "none"])
            .args(args)
            .env("PACENOTE_HOME", self.dir.join("home"))
            .env("PACENOTE_BASE_URL", format!("{}/v1", self.brain.url))
            .env("TEST_SECRET", "hunter2222")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the program starts");
        Program::greet(child, person).await
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[derive(Default)]
struct Heard {
    waiting: HashMap<u64, oneshot::Sender<Value>>,
    /// questions to the person
    asked: Vec<String>,
    /// what it said while it was busy
    steps: Vec<String>,
}

struct Program {
    child: Child,
    send: mpsc::UnboundedSender<Value>,
    heard: Arc<Mutex<Heard>>,
    id: AtomicU64,
    /// the notes that were shown last
    last: Mutex<String>,
    pipes: JoinSet<()>,
}

/// What a tool has answered
struct Told {
    text: String,
    bad: bool,
}

impl Program {
    async fn greet(mut child: Child, person: Option<bool>) -> Program {
        let mut input = child.stdin.take().expect("a pipe");
        let mut lines = BufReader::new(child.stdout.take().expect("a pipe")).lines();
        let (send, mut out) = mpsc::unbounded_channel::<Value>();
        let heard: Arc<Mutex<Heard>> = Arc::default();
        let mut pipes = JoinSet::new();
        pipes.spawn(async move {
            while let Some(m) = out.recv().await {
                if input.write_all(format!("{m}\n").as_bytes()).await.is_err() {
                    return;
                }
            }
        });
        let (ours, back) = (heard.clone(), send.clone());
        pipes.spawn(async move {
            while let Ok(Some(line)) = lines.next_line().await {
                let mut m: Value = serde_json::from_str(&line).unwrap_or_else(|_| panic!("not a line of JSON: {line}"));
                let words = |m: &Value| m["params"]["message"].as_str().unwrap_or("").to_string();
                match m["method"].as_str() {
                    Some("elicitation/create") => {
                        ours.lock().unwrap().asked.push(words(&m));
                        let result = json!({ "action": "accept", "content": { "allow": person == Some(true) } });
                        let _ = back.send(json!({ "jsonrpc": "2.0", "id": m["id"], "result": result }));
                    }
                    Some("notifications/progress") => ours.lock().unwrap().steps.push(words(&m)),
                    Some(_) => {}
                    None => {
                        let who = m["id"].as_u64().and_then(|id| ours.lock().unwrap().waiting.remove(&id));
                        let _ = who.expect("an answer to a question").send(m.take());
                    }
                }
            }
        });
        let p = Program { child, send, heard, id: AtomicU64::new(0), last: Mutex::default(), pipes };
        let can = if person.is_some() { json!({ "elicitation": {} }) } else { json!({}) };
        let hello = json!({ "protocolVersion": "2025-06-18", "capabilities": can, "clientInfo": { "name": "test", "version": "1.0.0" } });
        let about = p.request("initialize", hello).await.expect("a greeting");
        assert_eq!(about["serverInfo"]["name"], "pacenote");
        p.send.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).expect("it runs");
        p
    }

    /// The result, or what is wrong with the request
    async fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.id.fetch_add(1, Ordering::Relaxed) + 1;
        let (tell, reply) = oneshot::channel();
        self.heard.lock().unwrap().waiting.insert(id, tell);
        self.send.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })).expect("it runs");
        let mut m = tokio::time::timeout(Duration::from_secs(60), reply).await.expect("an answer in time").expect("it runs");
        if let Some(e) = m.get("error") {
            return Err(e["message"].as_str().unwrap_or("").into());
        }
        Ok(m["result"].take())
    }

    async fn call(&self, name: &str, args: Value) -> Told {
        let params = json!({ "name": name, "arguments": args, "_meta": { "progressToken": 1 } });
        let r = self.request("tools/call", params).await.expect("a result");
        Told { text: r["content"][0]["text"].as_str().expect("a text").into(), bad: r["isError"] == true }
    }

    /// Calls browse. `<Name>` becomes a number, looked up in what was returned before.
    async fn browse(&self, text: &str) -> Told {
        self.browse_for(text, Value::Null).await
    }

    async fn browse_for(&self, text: &str, task: impl Into<Value>) -> Told {
        let text = numbers(text, &format!("\nPAGE:{}", self.last.lock().unwrap()));
        let mut args = json!({ "do": text });
        if let Value::String(task) = task.into() {
            args["task"] = task.into();
        }
        let r = self.call("browse", args).await;
        if Regex::new(r"\[\d+\]").expect("a pattern").is_match(&r.text) {
            self.last.lock().unwrap().clone_from(&r.text);
        }
        r
    }

    fn asked(&self) -> Vec<String> {
        self.heard.lock().unwrap().asked.clone()
    }
}

#[test]
fn introduces_itself_and_its_tools_and_ends_when_nobody_needs_it() {
    site::run(async {
        let s = Stage::new().await;
        let mut p = s.program().await;
        let tools = p.request("tools/list", json!({})).await.expect("a list");
        let tools = tools["tools"].as_array().expect("a list");
        assert_eq!(tools.iter().map(|t| t["name"].as_str().unwrap_or("")).collect::<Vec<_>>(), ["browse", "remember", "do_task"]);
        assert!(tools.iter().all(|t| t["inputSchema"]["type"] == "object"));
        p.request("ping", json!({})).await.expect("a sign of life");
        p.browse(&format!("open {}", s.at("/"))).await;
        p.pipes.shutdown().await;
        let end = tokio::time::timeout(Duration::from_secs(10), p.child.wait()).await.expect("it ends").expect("a status");
        assert!(end.success());
    });
}

#[test]
fn browses_remembers_the_way_and_another_program_walks_it_again() {
    site::run(async {
        let s = Stage::new().await;
        let p = s.program().await;
        let start = format!("open {}", s.at("/"));
        let a = p.browse_for(&start, "Book a table for Ana Silva with 3 guests").await.text;
        has(&a, "^- opened ");
        has(&a, "PAGE: Start");
        has(&a, "The phone number is 555 0199");
        lacks(&a, "KNOWN WAY");
        has(&p.browse("click <Form>\nnext: name").await.text, "PAGE: Form");
        let c = p.browse("type <Name> Ana Silva\nselect <Guests> 3 guests\nclick <Book now>").await;
        assert!(!c.bad);
        has(&c.text, r#"(?s)typed "Ana Silva" into "Name".*chose "3 guests".*clicked "Book now".*PAGE: Booked.*who: Ana Silva"#);
        let d = p.call("remember", json!({ "inputs": { "name": "Ana Silva", "guests": "3 guests" }, "question": false })).await;
        has(&d.text, r#"Remembered as "Book a table for \{name\} with \{guests\}""#);

        let other = s.program().await;
        let e = other.browse_for(&start, "Book a table for Bo Li with 2 guests").await;
        has(
            &e.text,
            r#"KNOWN WAY: .*4 steps: clicked "Form", typed "Bo Li" into "Name", chose "2 guests" in "Guests", clicked "Book now""#,
        );
        let f = other.browse("repeat").await;
        has(&f.text, "walked to its end, and it ended on the same page as last time");
        has(&f.text, "(?s)who: Bo Li.*guests: 2 guests");
    });
}

#[test]
fn a_known_question_costs_one_call_also_when_the_address_is_a_part_of_the_task_or_left_out() {
    site::run(async {
        let s = Stage::new().await;
        let p = s.program().await;
        let pot = s.at("/product/pot");
        p.browse_for(&format!("open {pot}"), format!("How much is the pot? Begin at {pot}")).await;
        let r = p.call("remember", json!({ "inputs": { "item": "pot" }, "question": true, "answer": "£25.00" })).await;
        has(&r.text, r#"Remembered as "How much is the \{item\}\?".*read at the same place"#);
        for (start, words, right) in [("/product/pot", "How much is the pot?", "£25.00"), ("/product/cup", "How much is the cup?", "£9.00")]
        {
            let a = s.program().await.browse_for(&format!("open {}\nrepeat", s.at(start)), words).await;
            has(&a.text, &format!("The answer, read from the page just now where it stood last time.*: {right}"));
            has(&a.text, "To see its controls: look$");
        }
        // Said in other words, so the other AI has to decide.
        let words = format!("Open {} and tell me: How much is the cup?", s.at("/"));
        let a = s.program().await.browse_for(&format!("open {}\nrepeat", s.at("/")), words).await;
        has(&a.text, r#"KNOWN HERE:\n1\. "How much is the \{item\}\?", beginning at /product/\{item:url\}"#);
    });
    site::run(async {
        // Another product, and nothing in the task says which: the page of today counts.
        let s = Stage::new().await;
        let q = s.program().await;
        q.browse_for(&format!("open {}", s.at("/product/123")), "What does it cost?").await;
        q.call("remember", json!({ "inputs": {}, "question": true, "answer": "£10.00" })).await;
        let r = q.browse_for(&format!("open {}\nrepeat", s.at("/product/456")), "What does it cost?").await;
        has(&r.text, r": £99\.00");
        let lost = q.browse_for(&format!("open {}\nrepeat", s.at("/")), "What does it cost?").await;
        has(&lost.text, "PAGE: Start");
        lacks(&lost.text, "£");
    });
}

#[test]
fn another_ai_can_pick_the_way_itself_and_the_words_of_today_are_kept() {
    site::run(async {
        let s = Stage::new().await;
        let p = s.program().await;
        p.browse_for(&format!("open {}", s.at("/form")), "Book a table for Ana Silva with 3 guests").await;
        p.browse("type <Name> Ana Silva\nselect <Guests> 3 guests\nclick <Book now>").await;
        p.call("remember", json!({ "inputs": { "name": "Ana Silva", "guests": "3 guests" }, "question": false })).await;
        let again = format!("open {}\nrepeat", s.at("/form"));
        let a = p.browse_for(&again, "We are 2 guests and need a table, please book it for Bo Li").await;
        has(&a.text, r#"KNOWN HERE:\n1\. "Book a table for \{name\} with \{guests\}""#);
        has(&p.browse("repeat 1 name=Bo Li").await.text, "Say also what to use for: guests=");
        has(&p.browse("repeat 1 name=Bo Li; guests=2 guests").await.text, "(?s)walked to its end.*who: Bo Li.*guests: 2 guests");
        // The same words again, with other values, are now known at once.
        let b = s.program().await.browse_for(&again, "We are 1 guest and need a table, please book it for Cy").await;
        has(&b.text, "(?s)walked to its end.*who: Cy");
    });
}

#[test]
fn a_new_row_is_shown_with_its_tick_box() {
    site::run(async {
        let s = Stage::new().await;
        let p = s.program().await;
        let a = p.browse_for(&format!("open {}", s.at("/todo")), "Add tea and tick it").await.text;
        let field = Regex::new(r"\[(\d+)\] field New task").expect("a pattern").captures(&a).expect("the field")[1].to_string();
        p.browse(&format!("type {field} Milk +enter")).await;
        let b = p.browse(&format!("type {field} Tea +enter")).await;
        has(&b.text, r"NEW ON THE PAGE:\n# To do\n- \[\d+\] checkbox Done · Tea$");
    });
}

#[test]
fn sends_only_what_is_new_after_an_action_and_says_so_when_nothing_happened() {
    site::run(async {
        let s = Stage::new().await;
        let p = s.program().await;
        has(&p.browse(&format!("open {}", s.at("/zoo"))).await.text, "Strict field");
        let b = p.browse("type <City> Li").await;
        has(&b.text, "(?s)NEW ON THE PAGE:.*Lisbon, Portugal");
        lacks(&b.text, "Strict field");
        let c = p.browse("click \"Does nothing\"\nclick \"Load prices\"").await;
        has(&c.text, "(?i)nothing");
        has(&c.text, r#"Not carried out, because of what happened before: clicked "Load prices""#);
        has(&p.browse("look").await.text, "PAGE: Zoo");
        assert!(p.browse("click 9999").await.bad);
    });
}

#[test]
fn finds_and_reads_on_a_big_page() {
    site::run(async {
        let s = Stage::new().await;
        let p = s.program().await;
        let a = p.browse_for(&format!("open {}", s.at("/big")), "When is the refund desk open?").await;
        has(&a.text, r"\(shortened\)");
        has(&p.browse("find refund").await.text, "Refund form");
        let text = p.browse("read When is the refund desk open?").await.text;
        has(&text, "open from 10 to 12 on Tuesdays");
        lacks(&text, r"\[\d+\]");
        has(&p.call("remember", json!({ "inputs": {}, "question": true })).await.text, "Remembered");
    });
}

#[test]
fn several_tabs_at_the_same_time() {
    site::run(async {
        let s = Stage::new().await;
        let p = s.program().await;
        let open = |path: &str, tab: &str| p.call("browse", json!({ "do": format!("open {}", s.at(path)), "tab": tab }));
        let (a, b) = tokio::join!(open("/form", "one"), open("/shop", "two"));
        has(&a.text, "PAGE: Form");
        has(&b.text, "PAGE: Shop");
        has(&p.call("browse", json!({ "do": "look", "tab": "one" })).await.text, "PAGE: Form");
    });
}

#[test]
fn asks_the_person_before_paying_and_does_not_pay_when_nobody_can_be_asked() {
    site::run(async {
        let s = Stage::new().await;
        let cart = format!("open {}", s.at("/cart"));
        let yes = s.program_with(Some(true), &[]).await;
        yes.browse(&cart).await;
        has(&yes.browse("click <Pay now>").await.text, "Thank you");
        assert_eq!(yes.asked().len(), 1);
        has(&yes.asked()[0], "Pay now");
        let no = s.program_with(Some(false), &[]).await;
        no.browse(&cart).await;
        let r = no.browse("click <Pay now>").await;
        assert!(r.bad);
        lacks(&r.text, "Thank you");
        let silent = s.program().await;
        silent.browse(&cart).await;
        let alone = silent.browse("click <Pay now>").await;
        assert!(alone.bad);
        has(&alone.text, r"nobody has allowed that\. Tell the person\..*--yes");
        assert_eq!(s.site.seen().iter().filter(|x| *x == "POST /paid").count(), 1);
    });
}

#[tokio::test]
async fn a_question_that_nobody_answers_does_not_wait_for_ever() {
    let sent: Arc<Mutex<Vec<Value>>> = Arc::default();
    let ours = sent.clone();
    let peer = Peer::new(move |m| ours.lock().unwrap().push(m));
    let taken_back = |n: usize| {
        let last = sent.lock().unwrap().last().cloned().expect("a message");
        assert_eq!((&last["method"], &last["params"]["requestId"]), (&json!("notifications/cancelled"), &json!(format!("ask-{n}"))));
    };
    let going = CancellationToken::new();
    assert_eq!(peer.ask("Pay?", json!({}), &going, Duration::from_millis(20)).await, None);
    taken_back(1);
    let stop = CancellationToken::new();
    let late = async {
        tokio::time::sleep(Duration::from_millis(20)).await;
        stop.cancel();
    };
    assert_eq!(tokio::join!(peer.ask("Pay?", json!({}), &stop, PATIENCE), late).0, None);
    taken_back(2);
    assert_eq!(peer.ask("Pay?", json!({}), &stop, PATIENCE).await, None);
    assert_eq!(sent.lock().unwrap().len(), 4, "a call that is over asks nothing");
    let accepted = json!({ "action": "accept", "content": { "allow": true } });
    let nothing = Options { trails: Memory::Off, ..Default::default() };
    let server = pacenote::protocol::Protocol::new(peer.clone(), Arc::new(Server::new(nothing, peer.clone())));
    let answer = async {
        tokio::task::yield_now().await;
        server.receive(json!({ "jsonrpc": "2.0", "id": "ask-3", "result": accepted })).await;
    };
    assert_eq!(tokio::join!(peer.ask("Pay?", json!({}), &going, PATIENCE), answer).0, Some(accepted.clone()));
    assert_eq!(sent.lock().unwrap().len(), 5, "an answered question is not taken back");
}

#[test]
fn types_a_secret_only_on_the_website_the_person_has_named() {
    site::run(async {
        let s = Stage::new().await;
        let form = format!("open {}", s.at("/form"));
        let tied = s.program_with(None, &["--secret", "pass=TEST_SECRET@127.0.0.1"]).await;
        tied.browse(&form).await;
        let r = tied.browse("type <Name> {{pass}}").await;
        assert!(!r.bad, "{}", r.text);
        lacks(&r.text, "hunter2222");
        // The other AI chose where this task began. That does not make it the right website.
        let loose = s.program_with(None, &["--secret", "pass=TEST_SECRET"]).await;
        loose.browse(&form).await;
        has(&loose.browse("type <Name> {{pass}}").await.text, r"nobody has said to which website \{\{pass\}\} belongs");
    });
}

#[test]
fn hands_over_a_whole_task_with_progress_a_schema_and_a_report() {
    site::run(async {
        let s = Stage::new().await;
        std::fs::create_dir_all(&s.dir).expect("a folder");
        let file = s.dir.join("report.html");
        let p = s.program_with(None, &["--report", file.to_str().expect("a path")]).await;
        s.script.lock().unwrap().extend(["click <Form>", "type <Name> Bo\nclick <Book now>", "done Booked for Bo"]);
        let r = p.call("do_task", json!({ "task": "Book a table for Bo", "start": s.site.url, "schema": { "type": "object" } })).await;
        assert!(!r.bad, "{}", r.text);
        has(&r.text, r#"^\{"who":"Bo"\}"#);
        has(&p.heard.lock().unwrap().steps.join("; "), "typed \"Bo\"");
        has(&std::fs::read_to_string(&file).expect("a report"), "Book a table for Bo");
        s.script.lock().unwrap().push_back("fail there is no such thing");
        let f = p.call("do_task", json!({ "task": "Buy a rocket", "start": s.site.url })).await;
        assert!(f.bad);
        has(&f.text, "Not done: there is no such thing");
    });
}

#[test]
fn wrong_use_gets_a_helpful_answer() {
    site::run(async {
        let s = Stage::new().await;
        let p = s.program().await;
        has(&p.browse("click 3").await.text, "No page is open yet");
        has(&p.browse("hello there").await.text, "no command");
        has(&p.call("browse", json!({})).await.text, r"^Something is missing: `do` \(The commands, one per line\)$");
        has(&p.call("remember", json!({ "inputs": {}, "question": false })).await.text, "no task to remember");
        let e = p.request("tools/call", json!({ "name": "nothing", "arguments": {} })).await.expect_err("no such tool");
        has(&e, "unknown tool");
    });
}

/// The server without another program around it, so that the test can get at its browser
fn inside(dir: &Path, idle: Option<Duration>) -> Server {
    let memory = Memory::Given(pacenote::trail::Trails::new(dir));
    Server::new(Options { engine: Some(site::engine()), trails: memory, idle, ..Default::default() }, Peer::new(|_| {}))
}

async fn tell(server: &Server, tool: &str, args: Value) -> String {
    server.call(tool, args, Call::default()).await.expect("a tool of ours").text
}

async fn until_gone(browser: &Browser) {
    for _ in 0..200 {
        if browser.gone() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the browser is still there");
}

#[test]
fn a_browser_that_has_ended_is_started_again_and_the_task_is_not_forgotten() {
    site::run(async {
        let s = Stage::new().await;
        let server = inside(&s.dir, None);
        let open = format!("open {}", s.at("/form"));
        let form = tell(&server, "browse", json!({ "do": open, "task": "Book a table for Ana" })).await;
        has(&form, "PAGE: Form");
        let old = server.browser().await.expect("a browser");
        let pid = old.pid().expect("a number");
        assert!(std::process::Command::new("kill").args(["-9", &pid.to_string()]).status().expect("kill").success());
        until_gone(&old).await;
        has(&tell(&server, "browse", json!({ "do": "look" })).await, "^The page is gone: .* Begin again with: open https");
        has(&tell(&server, "browse", json!({ "do": open })).await, "PAGE: Form");
        assert_ne!(server.browser().await.expect("a browser").pid(), Some(pid));
        let steps = numbers("type <Name> Ana\nclick <Book now>", &format!("\nPAGE:{form}"));
        has(&tell(&server, "browse", json!({ "do": steps })).await, "PAGE: Booked");
        let r = tell(&server, "remember", json!({ "inputs": { "name": "Ana" }, "question": false })).await;
        has(&r, r#"Remembered as "Book a table for \{name\}""#);
        server.close().await;
    });
}

#[test]
fn a_browser_that_nobody_uses_for_a_long_time_is_closed() {
    site::run(async {
        let s = Stage::new().await;
        let server = inside(&s.dir, Some(Duration::from_millis(100)));
        tell(&server, "browse", json!({ "do": format!("open {}", s.at("/form")) })).await;
        let old = server.browser().await.expect("a browser");
        until_gone(&old).await;
        has(&tell(&server, "browse", json!({ "do": "look" })).await, "^The page is gone");
        has(&tell(&server, "browse", json!({ "do": format!("open {}\nlook", s.at("/shop")) })).await, "PAGE: Shop");
        server.close().await;
    });
}
