//! Two stand-ins, used by the other tests with `mod fake;`. `FakeAi` is a server that answers like Anthropic's and OpenAI's
//! do and speaks just enough HTTP for that. `Actor` needs no server: it is an AI that follows a script.
#![allow(dead_code)]

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use pacenote::Result;
use pacenote::ai::{Ai, Answer, Question};
use regex::Regex;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

/// A question as it has arrived
#[derive(Clone, Debug, Default)]
pub struct Asked {
    /// was it asked in the way of Anthropic?
    pub claude: bool,
    pub model: String,
    pub system: String,
    pub text: String,
    pub images: usize,
    pub schema: Option<Value>,
    pub body: Value,
    /// The names are in small letters.
    pub headers: HashMap<String, String>,
}

/// What the stand-in does with a question
#[derive(Clone, Debug)]
pub enum Say {
    Text(String),
    /// an answer that ends in an unusual way: the reason, and what was said until then
    Stop(&'static str, &'static str),
    /// HTTP status, kind of error, message
    Error(u16, &'static str, String),
    /// never answers
    Silence,
}

impl From<&str> for Say {
    fn from(text: &str) -> Self {
        Say::Text(text.into())
    }
}
impl From<String> for Say {
    fn from(text: String) -> Self {
        Say::Text(text)
    }
}

type Reply = Arc<dyn Fn(&Asked) -> Say + Send + Sync>;

pub struct FakeAi {
    pub url: String,
    seen: Arc<Mutex<Vec<Asked>>>,
    work: JoinHandle<()>,
}

impl FakeAi {
    pub async fn new(reply: impl Fn(&Asked) -> Say + Send + Sync + 'static) -> FakeAi {
        let door = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let url = format!("http://{}", door.local_addr().expect("an address"));
        let seen: Arc<Mutex<Vec<Asked>>> = Arc::default();
        let (reply, list): (Reply, _) = (Arc::new(reply), seen.clone());
        let work = tokio::spawn(async move {
            while let Ok((guest, _)) = door.accept().await {
                tokio::spawn(serve(guest, reply.clone(), list.clone()));
            }
        });
        FakeAi { url, seen, work }
    }

    /// Everything it was asked so far
    pub fn seen(&self) -> Vec<Asked> {
        self.seen.lock().unwrap().clone()
    }

    pub fn last(&self) -> Asked {
        self.seen().pop().expect("a question")
    }
}

impl Drop for FakeAi {
    fn drop(&mut self) {
        self.work.abort();
    }
}

async fn serve(guest: TcpStream, reply: Reply, seen: Arc<Mutex<Vec<Asked>>>) {
    let mut guest = BufReader::new(guest);
    while let Some((path, headers, body)) = request(&mut guest).await {
        let q = understood(&path, headers, body);
        seen.lock().unwrap().push(q.clone());
        let (status, kind, text) = match reply(&q) {
            Say::Silence => return std::future::pending().await,
            Say::Error(status, kind, message) if q.claude => {
                (status, "application/json", json!({ "type": "error", "error": { "type": kind, "message": message } }).to_string())
            }
            Say::Error(status, _, message) => (status, "application/json", json!({ "error": { "message": message } }).to_string()),
            Say::Text(text) if q.claude => (200, "text/event-stream", stream(&q.model, "end_turn", &text)),
            Say::Stop(why, text) if q.claude => (200, "text/event-stream", stream(&q.model, why, text)),
            Say::Text(text) => (200, "application/json", whole(&text)),
            Say::Stop(_, text) => (200, "application/json", whole(text)),
        };
        let head = format!("HTTP/1.1 {status} .\r\ncontent-type: {kind}\r\ncontent-length: {}\r\n\r\n", text.len());
        if guest.write_all(format!("{head}{text}").as_bytes()).await.is_err() {
            return;
        }
    }
}

/// Reads one HTTP request: its path, its headers and its body.
async fn request(guest: &mut BufReader<TcpStream>) -> Option<(String, HashMap<String, String>, Value)> {
    let mut lines = Vec::new();
    loop {
        let mut line = String::new();
        if guest.read_line(&mut line).await.ok()? == 0 {
            return None;
        }
        match line.trim_end() {
            "" => break,
            line => lines.push(line.to_string()),
        }
    }
    let path = lines.first()?.split(' ').nth(1)?.to_string();
    let headers: HashMap<String, String> =
        lines[1..].iter().filter_map(|l| l.split_once(':')).map(|(k, v)| (k.to_lowercase(), v.trim().to_string())).collect();
    let mut body = vec![0; headers.get("content-length").and_then(|n| n.parse().ok()).unwrap_or(0)];
    guest.read_exact(&mut body).await.ok()?;
    Some((path, headers, serde_json::from_slice(&body).unwrap_or_default()))
}

fn understood(path: &str, headers: HashMap<String, String>, body: Value) -> Asked {
    let claude = path.starts_with("/v1/messages");
    let content = &body["messages"][usize::from(!claude)]["content"];
    let list = content.as_array().cloned().unwrap_or_else(|| vec![json!({ "type": "text", "text": content })]);
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let schema = if claude { &body["output_config"]["format"]["schema"] } else { &body["response_format"]["json_schema"]["schema"] };
    Asked {
        claude,
        model: text(&body["model"]),
        system: text(if claude { &body["system"][0]["text"] } else { &body["messages"][0]["content"] }),
        text: list.iter().filter(|x| x["type"] == "text").map(|x| text(&x["text"])).collect(),
        images: list.iter().filter(|x| x["type"] != "text").count(),
        schema: Some(schema.clone()).filter(|s| !s.is_null()),
        headers,
        body,
    }
}

/// An answer in the way of OpenAI
fn whole(text: &str) -> String {
    let usage = json!({ "prompt_tokens": 120, "completion_tokens": 7, "prompt_tokens_details": { "cached_tokens": 20 } });
    json!({ "choices": [{ "message": { "content": text } }], "usage": usage }).to_string()
}

/// An answer in the way of Anthropic, piece by piece
fn stream(model: &str, stop: &str, text: &str) -> String {
    let usage = json!({ "input_tokens": 100, "cache_read_input_tokens": 50, "cache_creation_input_tokens": 0, "output_tokens": 1 });
    let message = json!({ "id": "msg_1", "type": "message", "role": "assistant", "model": model, "content": [], "stop_reason": null, "stop_sequence": null, "usage": usage });
    let mut events = vec![
        json!({ "type": "message_start", "message": message }),
        json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }),
    ];
    let signs: Vec<char> = text.chars().collect();
    for piece in signs.chunks(9) {
        let piece: String = piece.iter().collect();
        events.push(json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": piece } }));
    }
    events.push(json!({ "type": "content_block_stop", "index": 0 }));
    let delta = json!({ "stop_reason": stop, "stop_sequence": null });
    events.push(json!({ "type": "message_delta", "delta": delta, "usage": { "output_tokens": 9 } }));
    events.push(json!({ "type": "message_stop" }));
    events.iter().map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap_or(""))).collect()
}

/// Turns `<Name>` in a line into the number that the control has in the notes.
/// `<Row/Name>` looks for the control behind the text of its row.
pub fn numbers(line: &str, text: &str) -> String {
    let page = &text[text.rfind("\nPAGE:").unwrap_or(0)..];
    let mut out = String::new();
    let mut rest = line;
    while let Some((before, after)) = rest.split_once('<') {
        let (name, after) = after.split_once('>').expect("a closing >");
        out += before;
        out += &number(name, page).unwrap_or_else(|| panic!("\"{name}\" is not in the notes:\n{page}"));
        rest = after;
    }
    out + rest
}

/// The number of the first control in the notes whose line has this name in it, before the number of the next one
fn number(name: &str, page: &str) -> Option<String> {
    let (row, name) = name.split_once('/').unwrap_or(("", name));
    let page = &page[page.find(row)?..];
    for (at, _) in page.match_indices('[') {
        let (nr, after) = page[at + 1..].split_once(']')?;
        if nr.is_empty() || !nr.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if after.split(['[', '\n']).next().is_some_and(|line| line.contains(name)) {
            return Some(nr.into());
        }
    }
    None
}

/// Fails if the pattern is not in the text.
#[track_caller]
pub fn has(text: &str, pattern: &str) {
    assert!(Regex::new(pattern).expect("a pattern").is_match(text), "/{pattern}/ is not in:\n{text}");
}

/// Fails if the pattern is in the text.
#[track_caller]
pub fn lacks(text: &str, pattern: &str) {
    assert!(!Regex::new(pattern).expect("a pattern").is_match(text), "/{pattern}/ is in:\n{text}");
}

/// What the AI of a script says next: words, or a look at what it was shown before it speaks
enum Line {
    Say(String),
    Look(Box<dyn Fn(&str) -> String + Send + Sync>),
}

/// An AI that follows a script. `<Name>` in a line becomes the number of the control with that name,
/// looked up in what the agent showed, so a script only works if the notes are right.
#[derive(Default)]
pub struct Actor {
    lines: Mutex<VecDeque<Line>>,
    checks: Mutex<VecDeque<Value>>,
    vars: Vec<Value>,
    answers: bool,
    route: Option<Value>,
    questions: Mutex<Vec<Question>>,
}

impl Actor {
    pub fn new(lines: &[&str]) -> Actor {
        lines.iter().fold(Actor::default(), |ai, line| ai.say(line))
    }

    pub fn say(self, line: &str) -> Actor {
        self.lines.lock().unwrap().push_back(Line::Say(line.into()));
        self
    }

    /// Looks at what the agent shows, and then says something.
    pub fn look(self, look: impl Fn(&str) -> String + Send + Sync + 'static) -> Actor {
        self.lines.lock().unwrap().push_back(Line::Look(Box::new(look)));
        self
    }

    /// What it says when it is asked which words of the task are inputs
    pub fn inputs(mut self, vars: &[(&str, &str)]) -> Actor {
        self.vars = vars.iter().map(|(name, value)| json!({ "name": name, "value": value })).collect();
        self
    }

    /// The task is a question.
    pub fn answers(mut self) -> Actor {
        self.answers = true;
        self
    }

    /// What it finds when it checks the result. Without one it is content.
    pub fn check(self, verdict: Value) -> Actor {
        self.checks.lock().unwrap().push_back(verdict);
        self
    }

    /// What it says when it is asked whether a known way fits
    pub fn route(mut self, route: Value) -> Actor {
        self.route = Some(route);
        self
    }

    pub fn arc(self) -> Arc<Actor> {
        Arc::new(self)
    }

    /// The questions that begin with none of these words
    fn without(&self, begins: &[&str]) -> Vec<Question> {
        let all = self.questions.lock().unwrap();
        all.iter().filter(|q| !begins.iter().any(|b| q.system.starts_with(b))).cloned().collect()
    }

    /// Everything about the next step
    pub fn questions(&self) -> Vec<Question> {
        self.without(&["You check", "You turn one", "A web agent gets"])
    }

    pub fn asked(&self) -> usize {
        self.questions().len()
    }

    /// What it was shown, for the next step or to find a known way
    pub fn seen(&self, i: usize) -> String {
        self.without(&["You check", "You turn one"]).get(i).map_or_else(|| panic!("it was not asked {} times", i + 1), |q| q.text.clone())
    }

    /// The questions about the result
    pub fn checked(&self) -> Vec<Question> {
        self.questions.lock().unwrap().iter().filter(|q| q.system.starts_with("You check")).cloned().collect()
    }

    fn reply(&self, q: &Question) -> String {
        let is = |begin: &str| q.system.starts_with(begin);
        if is("You check") {
            return self.checks.lock().unwrap().pop_front().unwrap_or(json!({ "done": true, "missing": "" })).to_string();
        }
        if is("You turn one") {
            return json!({ "inputs": self.vars, "answer": self.answers }).to_string();
        }
        if is("A web agent gets") {
            return self.route.clone().unwrap_or(json!({ "route": 0, "inputs": [] })).to_string();
        }
        if is("You get a task and the text") {
            let hours = q.text.split_once("open from ").and_then(|(_, after)| after.split_once('.'));
            return hours.map_or("NOT FOUND".into(), |(hours, _)| format!("from {hours}"));
        }
        if is("Put the result") {
            return json!({ "hours": "10 to 12" }).to_string();
        }
        let line = self.lines.lock().unwrap().pop_front();
        match line.unwrap_or_else(|| panic!("the script is over, but the agent asks again:\n{}", q.text)) {
            Line::Say(line) => numbers(&line, &q.text),
            Line::Look(look) => numbers(&look(&q.text), &q.text),
        }
    }
}

impl Ai for Actor {
    fn model(&self) -> &str {
        "fake"
    }

    fn ask(&self, q: Question) -> BoxFuture<'_, Result<Answer>> {
        Box::pin(async move {
            self.questions.lock().unwrap().push(q.clone());
            Ok(answer(&self.reply(&q), q.schema.is_some()))
        })
    }
}

/// An answer as an AI gives it, with a price
pub fn answer(text: &str, data: bool) -> Answer {
    let json = data.then(|| serde_json::from_str(text).expect("JSON"));
    Answer { text: text.into(), json, input: 100, output: 10, cost: 0.001, ms: 1, model: "fake".into(), ..Default::default() }
}
