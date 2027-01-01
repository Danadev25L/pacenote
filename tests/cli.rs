//! The command line as a person uses it: the program itself, what it prints and how it ends.
//! `pacenote setup` is tested in `setup.rs`.

mod fake;
mod site;

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};

use fake::{Asked, FakeAi, has, lacks, numbers};
use regex::Regex;
use serde_json::{Value, json};
use site::Site;
use tokio::process::Command;

/// An AI that can book a table, pay, sign in, find a phone number and follow a link to another website
fn reply(q: &Asked) -> String {
    let find = |pattern: &str, text: &str| Regex::new(pattern).expect("a pattern").captures(text).map(|m| m[m.len() - 1].to_string());
    let task = find("TASK: (.*)", &q.text).unwrap_or_default();
    let name = find(r"for (\w+)", &task);
    let is = |begin: &str| q.system.starts_with(begin);
    if is("You check") {
        return json!({ "done": true, "missing": "" }).to_string();
    }
    if is("You turn one") {
        let inputs: Vec<Value> = name.iter().map(|n| json!({ "name": "name", "value": n })).collect();
        return json!({ "inputs": inputs, "answer": name.is_none() }).to_string();
    }
    if is("Put the result") {
        return json!({ "phone": "555 0199" }).to_string();
    }
    if is("You get a task and the text") {
        return find("555 0199", &q.text).unwrap_or("NOT FOUND".into());
    }
    if task.starts_with("Pay") {
        return numbers("click <Pay now>", &q.text);
    }
    if task.contains("phone number") {
        return "done 555 0199".into();
    }
    if task.contains("partner") {
        return match () {
            () if q.text.contains("PAGE: Start") => "done I was there".into(),
            () if q.text.contains("not on the list") => "fail I may not go there".into(),
            () => numbers("click <Partner>", &q.text),
        };
    }
    if q.text.contains("PAGE: Booked") {
        return "done Booked".into();
    }
    if task.starts_with("Sign in") {
        return if q.text.contains("typed") { "done".into() } else { numbers("type <Name> {{pin}}", &q.text) };
    }
    match name {
        Some(_) if q.text.contains("PAGE: Start") => numbers("click <Form>", &q.text),
        Some(name) => numbers(&format!("type <Name> {name}\nclick <Book now>"), &q.text),
        None => "fail I do not know how".into(),
    }
}

/// A website, a stand-in for an AI company and a folder of its own, new for every test
struct Stage {
    site: Site,
    brain: FakeAi,
    dir: PathBuf,
}

struct Ran {
    code: Option<i32>,
    out: String,
    err: String,
}

impl Stage {
    async fn new() -> Stage {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("pacenote-cli-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).expect("a folder");
        Stage { site: Site::start().await, brain: FakeAi::new(|q| reply(q).into()).await, dir }
    }

    fn at(&self, path: &str) -> String {
        format!("{}{path}", self.site.url)
    }

    fn file(&self, name: &str) -> String {
        self.dir.join(name).to_str().expect("a path").into()
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.join(name)).expect("a file")
    }

    async fn with(&self, args: &[&str], other: &[(&str, &str)]) -> Ran {
        let out = Command::new(env!("CARGO_BIN_EXE_pacenote"))
            .args(args)
            .env("PACENOTE_HOME", self.dir.join("home"))
            .env("PACENOTE_BASE_URL", format!("{}/v1", self.brain.url))
            .envs([("PACENOTE_FAST_MODEL", "custom:fake"), ("PIN", "4711"), ("NO_COLOR", "1")])
            .envs(other.iter().copied())
            .stdin(Stdio::null())
            .output()
            .await
            .expect("the program starts");
        let text = |bytes: Vec<u8>| String::from_utf8(bytes).expect("a text");
        Ran { code: out.status.code(), out: text(out.stdout), err: text(out.stderr) }
    }

    async fn pacenote(&self, args: &[&str]) -> Ran {
        self.with(args, &[]).await
    }

    /// With the browser of the tests, and no strong AI
    async fn go(&self, args: &[&str]) -> Ran {
        let engine = site::engine().to_string();
        self.pacenote(&[args, &["--strong", "none", "--browser", &engine]].concat()).await
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn help_version_and_wrong_use() {
    site::run(async {
        let s = Stage::new().await;
        let (a, b, c, d, e, f) = tokio::join!(
            s.pacenote(&[]),
            s.pacenote(&["--version"]),
            s.pacenote(&["--wrong"]),
            s.pacenote(&["do something"]),
            s.pacenote(&["x", "--start", "a.com", "--steps", "many"]),
            s.pacenote(&["x", "--start", "a.com", "--secret", "pin=NOT_THERE"]),
        );
        has(&a.out, "pacenote \"<task>\" --start");
        has(&b.out, r"^\d+\.\d+\.\d+\n$");
        assert_eq!([a.code, b.code, c.code, d.code, e.code, f.code], [Some(0), Some(0), Some(2), Some(2), Some(2), Some(2)]);
        has(&d.err, "Add --start");
        has(&e.err, "--steps needs a number");
        has(&f.err, "NOT_THERE is empty");
    });
}

#[test]
fn answers_on_stdout_and_everything_else_on_stderr() {
    site::run(async {
        let s = Stage::new().await;
        let r = s.go(&["What is the phone number?", "--start", &s.site.url]).await;
        assert_eq!(r.code, Some(0), "{}", r.err);
        assert_eq!(r.out, "555 0199\n");
        has(&r.err, "AI call");
        std::fs::write(s.dir.join("schema.json"), r#"{"type":"object"}"#).expect("a file");
        let j = s.go(&["What is the phone number?", "--start", &s.site.url, "--schema", &s.file("schema.json"), "--quiet"]).await;
        assert_eq!(serde_json::from_str::<Value>(&j.out).expect("JSON"), json!({ "phone": "555 0199" }));
        assert_eq!(j.err, "");
        let n = s.go(&["Fly to the moon", "--start", &s.site.url]).await;
        assert_eq!((n.code, n.out.as_str()), (Some(1), ""));
        has(&n.err, "Not done: I do not know how");
    });
}

#[test]
fn gets_along_with_one_ai_of_your_own_without_claude() {
    site::run(async {
        let s = Stage::new().await;
        let (nothing, engine) = (s.file("nothing"), site::engine().to_string());
        let keys = [("ANTHROPIC_API_KEY", ""), ("ANTHROPIC_AUTH_TOKEN", ""), ("ANTHROPIC_PROFILE", "")];
        let alone = [&[("PATH", "/usr/bin:/bin"), ("XDG_CONFIG_HOME", nothing.as_str())], keys.as_slice()].concat();
        let n = s.with(&["Fly to the moon", "--start", &s.site.url, "--browser", &engine], &alone).await;
        has(&n.err, "Not done: I do not know how");
        let none = s.with(&["doctor"], &[alone.as_slice(), &[("PACENOTE_FAST_MODEL", "")]].concat()).await;
        has(&none.out, "No AI yet");
    });
}

#[test]
fn learns_lists_exports_and_forgets_a_way() {
    site::run(async {
        let s = Stage::new().await;
        let a = s.go(&["Book a table for Ana", "--start", &s.at("/form"), "--json", "--report", &s.file("r.html")]).await;
        assert_eq!(a.code, Some(0), "{}", a.err);
        assert_eq!(serde_json::from_str::<Value>(&a.out).expect("JSON")["route"], "Book a table for {name}");
        has(&s.read("r.html"), "Book a table for Ana");
        let b = s.go(&["Book a table for Bo", "--start", &s.at("/form")]).await;
        has(&b.err, "0 AI calls.*the way was known");
        let place = s.site.url.trim_start_matches("http://");
        has(&s.pacenote(&["routes"]).await.out, r"1  Book a table for \{name\}");
        has(&s.pacenote(&["routes", place, "1"]).await.out, r#"1\. typed "\{name\}" into "Name"\n  2\. clicked "Book now""#);
        has(&s.pacenote(&["routes", place, "1", "--playwright"]).await.out, "export async function bookATableFor");
        has(&s.pacenote(&["routes", "forget", place, "1"]).await.out, "Forgot 1 way");
        lacks(&s.pacenote(&["routes"]).await.out, "Book a table");
        assert_eq!(s.pacenote(&["routes", "nowhere.example"]).await.code, Some(2));
    });
}

#[test]
fn a_batch_from_a_file_one_line_of_json_per_task() {
    site::run(async {
        let s = Stage::new().await;
        let di = json!({ "task": "Book a table for Di", "start": s.at("/form") });
        std::fs::write(s.dir.join("jobs.txt"), format!("Book a table for Cy\n{di}\nWhat is the phone number?\n")).expect("a file");
        let r = s.go(&["batch", &s.file("jobs.txt"), "--start", &s.at("/"), "--parallel", "2"]).await;
        let lines: Vec<Value> = r.out.lines().map(|l| serde_json::from_str(l).expect("JSON")).collect();
        assert_eq!(lines.len(), 3, "{}", r.err);
        let about = |word: &str| lines.iter().find(|l| l["task"].as_str().is_some_and(|t| t.contains(word))).expect("a line");
        assert_eq!(about("phone")["answer"], "555 0199");
        assert_eq!(about("Di")["ok"], true);
        has(&r.err, "of 3 done");
        assert_eq!(s.pacenote(&["batch", &s.file("jobs.txt")]).await.code, Some(2));
    });
}

#[test]
fn without_a_person_nothing_is_paid_unless_yes() {
    site::run(async {
        let s = Stage::new().await;
        let paid = || s.site.seen().iter().any(|x| x == "POST /paid");
        let a = s.go(&["Pay the cart", "--start", &s.at("/cart"), "--steps", "3"]).await;
        assert_eq!(a.code, Some(1), "{}", a.err);
        assert!(!paid());
        s.go(&["Pay the cart", "--start", &s.at("/cart"), "--steps", "1", "--yes"]).await;
        assert!(paid());
    });
}

#[test]
fn only_keeps_it_on_the_websites_that_are_named() {
    site::run(async {
        let s = Stage::new().await;
        let start = s.at("/notes");
        // The partner is at localhost. For a browser that is another website than 127.0.0.1.
        let look = |only| ["Look at the partner", "--start", &start, "--only", only];
        let one = s.go(&look("127.0.0.1")).await;
        assert_eq!((one.code, one.out.as_str()), (Some(1), ""), "{}", one.err);
        has(&one.err, r"localhost is not on the list of allowed websites \(127\.0\.0\.1\)");
        lacks(&s.brain.seen().iter().map(|q| q.text.as_str()).collect::<String>(), "PAGE: Start");
        let both = s.go(&look("127.0.0.1, localhost")).await;
        assert_eq!((both.code, both.out.as_str()), (Some(0), "I was there\n"), "{}", both.err);
    });
}

#[test]
fn a_secret_never_reaches_the_ai_the_output_or_the_replay() {
    site::run(async {
        let s = Stage::new().await;
        let r = s.go(&["Sign in", "--start", &s.at("/form"), "--secret", "pin=PIN", "--json", "--report", &s.file("s.html")]).await;
        assert_eq!(r.code, Some(0), "{}", r.err);
        has(&r.err, r#"typed "\{\{pin\}\}" into "Name""#);
        let sent: Vec<String> = s.brain.seen().iter().map(|q| q.body.to_string()).collect();
        assert!(!sent.is_empty());
        for text in [r.out, r.err, s.read("s.html"), sent.join("\n")] {
            lacks(&text, "4711");
        }
    });
}

#[test]
fn notes_and_read() {
    site::run(async {
        let s = Stage::new().await;
        let a = s.go(&["notes", &s.at("/form")]).await;
        has(&a.out, r"(?s)^PAGE: Form [^\n]*\n.*field Name.*\d+ of \d+ controls");
        let b = s.go(&["read", &s.at("/big"), "When is the refund desk open?", "--budget", "60"]).await;
        has(&b.out, "from 10 to 12 on Tuesdays");
    });
}

/// A Lightpanda that does not run on this computer
#[cfg(unix)]
fn broken(stage: &Stage) -> String {
    use std::os::unix::fs::PermissionsExt;
    let at = stage.file("lightpanda");
    std::fs::write(&at, "#!/bin/sh\necho \"a library is too old\" >&2\nexit 1\n").expect("written");
    std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o755)).expect("may run");
    at
}

#[cfg(unix)]
#[test]
fn where_lightpanda_does_not_start_doctor_says_why_and_chrome_does_the_work() {
    site::run(async {
        let t = Stage::new().await;
        let (bad, form) = (broken(&t), t.at("/form"));
        let here = [("PACENOTE_BROWSER", bad.as_str()), ("PACENOTE_ENGINE", "")];
        let any = [here[0], here[1], ("CHROME_PATH", env!("CARGO_BIN_EXE_pacenote"))];
        let (free, named) = (["notes", &form], ["notes", &form, "--browser", "lightpanda"]);
        let (told, open, named) = tokio::join!(t.with(&["doctor"], &any), t.with(&free, &here), t.with(&named, &here));
        has(&told.out, r"✓ Lightpanda at .* does not start: a library is too old\n {2}So Chrome does the work");
        if pacenote::engine::find_chrome().is_some() {
            assert_eq!(open.code, Some(0), "{}", open.err);
            has(&open.err, r"did not start\. a library is too old\. Chrome is used instead\.");
            has(&open.out, r"^PAGE: Form [^\n]*\n");
        } else {
            assert_eq!((open.code, open.out.as_str()), (Some(1), ""));
            has(&open.err, r"did not start\. a library is too old");
        }
        assert_eq!((named.code, named.out.as_str()), (Some(1), ""));
        has(&named.err, r"did not start\. a library is too old\s*$");
    });
}
