//! The agent: looks, asks the AI, acts, checks, and remembers what worked.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use futures_util::future::BoxFuture;
use regex::Regex;
use serde::{Serialize, Serializer};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

use crate::act::Outcome;
use crate::ai::{self, Ai, AiOptions, Answer, Question, make_ai};
use crate::engine::{Browser, Engine, Launch, Open, Page};
use crate::guard::{Allow, AskPerson, Guard, Rules, Secret};
use crate::js;
use crate::notes::{BUDGET, Notes};
use crate::prompt::{ANSWER, CHECK, FORM, SYSTEM, Turn, check_schema, turn};
use crate::say::{parse, tell};
use crate::session::{Event, Gist, Lesson, On, Session, Visit, Why};
use crate::trace::{Did, Ended, Entry, Trace};
use crate::trail::{Act, Route, Small, Trails, Var, Vars, vars_question};
use crate::types::{Cmd, Error, Kind, Result, Spent, Verb};

/// The number of a control in the notes. It says nothing about whether the page is the same.
static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[[0-9]+\]").expect("a fixed pattern"));
/// Buttons that appear next to a field as soon as there is something in it
static AROUND: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i-u)clear|reset|close|show|hide").expect("a fixed pattern"));

/// Answers a question of the agent. Nothing or an empty text means that nobody knows.
pub type Reply = Arc<dyn Fn(String) -> BoxFuture<'static, Option<String>> + Send + Sync>;
/// Shows the AI something else than the notes.
pub type View = Arc<dyn for<'a> Fn(&'a Session) -> BoxFuture<'a, Result<Notes>> + Send + Sync>;

/// The AI that takes over when the first one is stuck
#[derive(Clone, Default)]
pub enum Strong {
    /// `ai::strong()`, if it can be asked. Somebody who only has an AI on their own computer gets along without it.
    #[default]
    Usual,
    Off,
    Given(Arc<dyn Ai>),
}

/// Where the ways are remembered
#[derive(Clone, Default)]
pub enum Memory {
    /// in the folder `trail::home()`
    #[default]
    Usual,
    Off,
    Given(Trails),
}

/// How a task is done. Everything has a sensible default.
#[derive(Clone, Default)]
pub struct Options {
    /// Address to begin at. Without one it is the page that is open.
    pub start: String,
    /// which browser is started, if none is given
    pub engine: Option<Engine>,
    /// a browser that is already running
    pub browser: Option<Browser>,
    /// a page that is already open
    pub page: Option<Page>,
    /// a saved sign-in, from `Page::save_state`
    pub state: Option<Value>,
    /// the AI for normal steps, `ai::fast()` if not set
    pub ai: Option<Arc<dyn Ai>>,
    pub strong: Strong,
    /// tokens per page
    pub budget: Option<f64>,
    /// how often the AI may be asked for the next step, 40 if not set
    pub max_steps: Option<u32>,
    /// in dollars
    pub max_cost: Option<f64>,
    /// websites it may visit, all if empty
    pub only: Vec<String>,
    pub secrets: Vec<Secret>,
    /// paying, deleting, sending and uploading files that the task does not name
    pub allow: Allow,
    /// asks a person about a risky action
    pub confirm: Option<AskPerson>,
    /// answers a question of the agent
    pub answer: Option<Reply>,
    /// JSON schema for the final answer
    pub schema: Option<Value>,
    pub trails: Memory,
    /// Takes the word of the AI for it that the task is done, without a second look.
    pub unchecked: bool,
    pub view: Option<View>,
    /// tells the AI how to read what `view` shows
    pub system: Option<String>,
    /// gets told what is going on
    pub on: Option<On>,
    pub signal: Option<CancellationToken>,
    /// The words of the person, if the task is not in their own words. Only files that are named there may be uploaded without asking.
    pub goal: Option<String>,
}

/// What came of a task. As JSON it is what `pacenote --json` prints.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Finished {
    pub ok: bool,
    pub answer: String,
    /// what went wrong, if it is not ok
    #[serde(skip_serializing_if = "String::is_empty")]
    pub why: String,
    /// what the agent needs to know from a person
    #[serde(skip_serializing_if = "String::is_empty")]
    pub question: String,
    /// the answer in the form of your schema
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    /// did the check agree?
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sure: Option<bool>,
    /// where it ended
    pub url: String,
    pub turns: u32,
    pub actions: usize,
    pub spent: Spent,
    pub ms: u64,
    /// was the way known from before?
    pub known: bool,
    /// what was learned
    #[serde(serialize_with = "in_words")]
    pub route: Option<Route>,
    /// everything, for the replay
    #[serde(skip)]
    pub trace: Trace,
    /// what was done, for the machine and in words
    #[serde(skip)]
    pub acts: Vec<Act>,
    #[serde(skip)]
    pub told: Vec<String>,
}

fn in_words<S: Serializer>(route: &Option<Route>, to: S) -> std::result::Result<S::Ok, S::Error> {
    route.as_ref().map(|r| &r.goal).serialize(to)
}

/// Does one task and returns what came of it.
pub async fn run(goal: &str, o: Options) -> Result<Finished> {
    Agent::new(o).run(goal).await
}

/// Does tasks, one after the other.
pub struct Agent {
    o: Options,
    ai: Arc<dyn Ai>,
    strong: Option<Arc<dyn Ai>>,
    trails: Option<Trails>,
    /// a short name for the form that the answer shall have
    tag: String,
}

impl Agent {
    pub fn new(o: Options) -> Agent {
        let ai = o.ai.clone().unwrap_or_else(|| make_ai(&ai::fast(), AiOptions::default()));
        let strong = match &o.strong {
            Strong::Usual => Some(ai::strong()).filter(|m| ai::usable(m)).map(|m| make_ai(&m, AiOptions::default()) as Arc<dyn Ai>),
            Strong::Off => None,
            Strong::Given(ai) => Some(ai.clone()),
        };
        let trails = match &o.trails {
            Memory::Usual => Some(Trails::default()),
            Memory::Off => None,
            Memory::Given(t) => Some(t.clone()),
        };
        let tag = o.schema.as_ref().map_or_else(String::new, tag_of);
        Agent { o, ai, strong, trails, tag }
    }

    /// Does one task. An error means that no other task could be done either: there is no AI, or no browser.
    pub async fn run(&self, goal: &str) -> Result<Finished> {
        if let Some(page) = &self.o.page {
            return self.on(page, goal).await;
        }
        if let Some(browser) = &self.o.browser {
            return self.with(browser, goal).await;
        }
        let on = self.o.on.clone();
        let say = move |text: &str| on.iter().for_each(|on| on(Event::Info { text: text.into() }));
        let browser = Browser::launch(Launch { browser: self.o.engine, say: Some(Arc::new(say)), ..Launch::default() }).await?;
        let r = self.with(&browser, goal).await;
        browser.close().await;
        r
    }

    /// Does it on a page of its own.
    async fn with(&self, browser: &Browser, goal: &str) -> Result<Finished> {
        let page = browser.new_page(Open { state: self.o.state.clone(), ..Open::default() }).await?;
        let r = self.on(&page, goal).await;
        page.close().await;
        r
    }

    async fn on(&self, page: &Page, goal: &str) -> Result<Finished> {
        let o = &self.o;
        let guard = Arc::new(Guard::new(Rules {
            allow: o.allow,
            ask: o.confirm.clone(),
            only: o.only.clone(),
            secrets: o.secrets.clone(),
            start: if o.start.is_empty() { page.here().await?.url } else { o.start.clone() },
            goal: o.goal.clone().unwrap_or_else(|| goal.into()),
            how: String::new(),
        }));
        let visit = Visit { goal: goal.into(), start: o.start.clone(), guard, trails: self.trails.clone(), on: o.on.clone() };
        let r = Run::new(self, Session::new(page.clone(), visit)).go().await;
        page.halt("");
        r
    }
}

/// The same form always has the same name.
fn tag_of(schema: &Value) -> String {
    Sha256::digest(schema.to_string()).iter().take(6).map(|b| format!("{b:02x}")).collect()
}

/// How a run has ended
#[derive(Clone, Default)]
struct End {
    ok: bool,
    answer: String,
    why: String,
    question: String,
    data: Option<Value>,
    sure: Option<bool>,
    /// an AI has just read the answer on the page
    read: bool,
}

impl End {
    fn no(why: impl Into<String>) -> End {
        End { why: why.into(), ..End::default() }
    }
}

/// Asks the AIs, and keeps count of what that costs.
struct Caller<'a> {
    o: &'a Options,
    spent: Mutex<Spent>,
}

impl Caller<'_> {
    fn spent(&self) -> Spent {
        *self.spent.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn stopped(&self) -> bool {
        self.o.signal.as_ref().is_some_and(CancellationToken::is_cancelled)
    }

    async fn ask(&self, ai: &dyn Ai, q: Question) -> Result<Answer> {
        if let Some(limit) = self.o.max_cost.filter(|&c| c > 0.0 && self.spent().cost >= c) {
            return Err(Error::new(format!("the limit of ${limit} is used up")));
        }
        let stop = self.o.signal.clone().unwrap_or_default();
        let a = tokio::select! {
            biased;
            () = stop.cancelled() => return Err(Error::new("stopped")),
            a = ai.ask(Question { signal: self.o.signal.clone(), ..q }) => a?,
        };
        let mut spent = self.spent.lock().unwrap_or_else(PoisonError::into_inner);
        spent.calls += 1;
        spent.input += a.input;
        spent.output += a.output;
        spent.cost += a.cost;
        Ok(a)
    }

    /// The same for a small question of the memory. Only its JSON counts.
    fn small<'a>(&'a self, ai: &'a dyn Ai, q: Small) -> BoxFuture<'a, Result<Value>> {
        Box::pin(async move { Ok(self.ask(ai, q.into()).await?.json.unwrap_or_default()) })
    }
}

impl From<Small> for Question {
    fn from(q: Small) -> Self {
        Question { system: q.system.into(), schema: Some(q.schema), text: q.text, ..Question::default() }
    }
}

/// How the AI writes a secret
fn placeholder(name: &str) -> String {
    format!("{{{{{name}}}}}")
}

/// Several lines, or nothing at all
fn block(title: &str, lines: &[String]) -> String {
    if lines.is_empty() { String::new() } else { format!("{title}:\n{}\n", lines.join("\n")) }
}

/// One task that is being done
struct Run<'a> {
    by: &'a Agent,
    s: Session,
    calls: Caller<'a>,
    turns: u32,
    /// What the AI is told besides the notes: in this round only ...
    extra: String,
    /// ... for one step of a known way ...
    order: String,
    /// ... and about a similar task from earlier
    hint: String,
    /// how many commands in a row have not worked
    trouble: u32,
    /// for how many rounds the stronger AI stays in charge
    strong_for: u32,
    /// how often every page was shown
    seen: HashMap<String, u32>,
    /// how often the check has said no, and what was missing
    doubts: u32,
    missing: String,
    gave_up: bool,
}

impl<'a> Run<'a> {
    fn new(by: &'a Agent, s: Session) -> Run<'a> {
        Run {
            by,
            s,
            calls: Caller { o: &by.o, spent: Mutex::default() },
            turns: 0,
            extra: String::new(),
            order: String::new(),
            hint: String::new(),
            trouble: 0,
            strong_for: 0,
            seen: HashMap::new(),
            doubts: 0,
            missing: String::new(),
            gave_up: false,
        }
    }

    async fn go(mut self) -> Result<Finished> {
        let page = self.s.page.clone();
        let stop = self.by.o.signal.clone().unwrap_or_default();
        let work = self.work();
        tokio::pin!(work);
        tokio::select! {
            biased;
            // Whoever says stop means now, and not when the page has loaded.
            () = stop.cancelled() => { page.halt("stopped"); work.await }
            r = &mut work => r,
        }
    }

    /// An error is a result too, as long as another task could still work.
    async fn work(&mut self) -> Result<Finished> {
        match self.task().await {
            Err(e) if !e.last => {
                let why = if self.calls.stopped() { "stopped".into() } else { e.text };
                self.finish(End::no(why)).await
            }
            r => r,
        }
    }

    async fn task(&mut self) -> Result<Finished> {
        let start = &self.by.o.start;
        if !start.is_empty() {
            self.s.say(Event::Open { url: start.clone() });
            self.s.page.goto(start).await?;
        }
        self.s.see().await?;
        if let Some(off) = self.s.guard.address(&self.s.here.url) {
            return self.finish(End::no(off)).await;
        }
        self.s.start_url = self.s.here.url.clone();
        let end = match self.replay().await? {
            Some(end) => end,
            None => self.explore().await?,
        };
        self.finish(end).await
    }

    // ------------------------------------------------------------- the normal way

    async fn explore(&mut self) -> Result<End> {
        let max = self.by.o.max_steps.filter(|&n| n > 0).unwrap_or(40);
        while self.turns < max {
            if let Some(end) = self.turn(false).await? {
                return Ok(end);
            }
        }
        Ok(End::no(format!("it was not finished after {max} steps")))
    }

    /// One round: show the page, ask, act. With `one`, only a single action is carried out.
    async fn turn(&mut self, one: bool) -> Result<Option<End>> {
        self.turns += 1;
        let Some((view, helped)) = self.show().await? else { return Ok(Some(End::no("it went round in circles"))) };
        let by = self.by;
        let ai = by.strong.as_ref().filter(|_| helped).unwrap_or(&by.ai);
        if helped {
            self.strong_for -= 1;
        }
        let extra = self.besides();
        let q = self.question(&view, &extra, helped).await?;
        let a = self.calls.ask(&**ai, q).await?;
        let plan = parse(&a.text);
        let entry = self.s.record(Entry {
            view: view.text.clone(),
            whole: view.whole,
            shown: view.seen as u64,
            of: view.controls as u64,
            left: view.left.clone(),
            extra: Some(extra),
            ..heard(ai.model(), &a)
        });
        if !plan.note.is_empty() {
            self.s.remembered.push(js::cut(&plan.note, 400));
        }
        self.extra.clear();
        self.s.look = plan.next;
        self.s.wide = false;
        let text = in_short(&plan.cmds);
        self.s.say(Event::Think { turn: self.turns, model: ai.model().into(), tokens: a.input, text });
        if plan.cmds.is_empty() {
            self.extra = "Your last reply had no command in it. Reply with commands only.".into();
            self.trouble += 1;
            return Ok(None);
        }
        self.carry_out(&plan.cmds, &view, entry, one).await
    }

    /// What the AI gets to see, and whether it is the stronger one. Nothing if it goes round in circles.
    async fn show(&mut self) -> Result<Option<(Notes, bool)>> {
        loop {
            let helped = self.strong_for > 0;
            let view = match &self.by.o.view {
                Some(view) => view(&self.s).await?,
                None => self.s.view(self.by.o.budget.filter(|&b| b > 0.0).unwrap_or(BUDGET) * if helped { 1.8 } else { 1.0 }),
            };
            // The same page again and again, or one failure after the other? Then the stronger AI takes over for a while.
            let again = self.seen.entry(format!("{}|{}", self.s.here.url, NUMBER.replace_all(&view.text, ""))).or_default();
            *again += 1;
            if *again > 7 {
                return Ok(None);
            }
            let stuck = !helped && (self.trouble >= 2 || *again == 4);
            let Some(strong) = self.by.strong.as_ref().filter(|_| stuck) else { return Ok(Some((view, helped))) };
            *again -= 1;
            self.strong_for = 4;
            self.trouble = 0;
            self.s.say(Event::Info { text: format!("Stuck, so {} takes over for a few steps.", strong.model()) });
        }
    }

    /// Everything the AI is told besides the notes
    fn besides(&self) -> String {
        let secrets: Vec<String> = self.s.guard.names().iter().map(|n| placeholder(n)).collect();
        let typed = format!("Secrets you may type, written exactly like this: {}", secrets.join(" "));
        let lines = [
            self.hint.as_str(),
            &self.order,
            &self.extra,
            if secrets.is_empty() { "" } else { &typed },
            if self.by.o.answer.is_some() { "If only the person can know something you need, write: ask <question>" } else { "" },
            if self.s.here.wall.is_empty() {
                ""
            } else {
                "This website asks visitors to prove they are human. Do not try to get around that. Use another website, or fail."
            },
        ];
        lines.into_iter().filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
    }

    async fn question(&self, view: &Notes, extra: &str, helped: bool) -> Result<Question> {
        let s = &self.s;
        let (title, url) = (s.title(), s.url());
        let text = turn(&Turn { goal: &s.goal, history: &s.told, notes: &s.remembered, title: &title, url: &url, view, extra });
        // A secret that can be read on the page would be on a picture of it, too.
        let nodes = &s.snap.nodes;
        let bare =
            s.guard.names().iter().map(|n| placeholder(n)).any(|m| nodes.iter().any(|n| [&n.t, &n.n, &n.v].iter().any(|x| x.contains(&m))));
        // What is painted on a canvas can only be seen. The reader leaves a line in its place.
        let painted = nodes.iter().any(|n| n.t.starts_with("[canvas:"));
        let picture = s.page.browser().kind() == Engine::Chrome && !bare && (painted || helped);
        Ok(Question {
            system: self.by.o.system.clone().unwrap_or_else(|| SYSTEM.clone()),
            text,
            images: if picture { vec![s.page.screenshot().await?] } else { Vec::new() },
            effort: helped.then(|| "medium".into()),
            ..Question::default()
        })
    }

    /// Carries the commands out as long as nothing unexpected happens.
    async fn carry_out(&mut self, cmds: &[Cmd], view: &Notes, entry: usize, one: bool) -> Result<Option<End>> {
        let had: HashSet<u32> = self.s.snap.nodes.iter().map(|n| n.i).collect();
        let mut done = 0;
        for (k, cmd) in cmds.iter().enumerate() {
            let next = cmds.get(k + 1);
            let cmd = self.s.meant(cmd, next).await;
            let value = cmd.value.as_deref().unwrap_or("");
            match cmd.verb {
                Verb::Done | Verb::Fail => return self.judge(cmd.verb, value).await,
                Verb::Ask => return Ok(self.wonder(value).await),
                Verb::Find => {
                    self.find(&cmd, value, view.whole, entry);
                    return Ok(None);
                }
                _ => {}
            }
            let r = self.s.act(&cmd, Some(view)).await?;
            let i = r.node.as_ref().map(|n| n.i).filter(|&i| i > 0);
            self.s.did(entry, Did { say: self.s.told.last().cloned().unwrap_or_default(), ok: r.ok, idle: r.idle, i });
            if let Some(text) = r.text.as_deref().filter(|t| !t.is_empty()) {
                self.extra = format!("About \"{value}\" this page says:\n\"\"\"\n{}\n\"\"\"", self.s.guard.hide(text));
                return Ok(None);
            }
            self.trouble = if r.ok && !r.idle { 0 } else { self.trouble + 1 };
            done = k + 1;
            if !r.ok || r.moved || r.idle || one || next.is_some_and(|next| surprise(&cmd, next, &r, &had)) {
                break;
            }
        }
        let rest: Vec<Cmd> = cmds[done..].iter().filter(|c| !matches!(c.verb, Verb::Done | Verb::Fail)).cloned().collect();
        if !rest.is_empty() && !one {
            self.extra = format!("Because of what happened, this was not carried out: {}.", in_short(&rest));
        }
        Ok(None)
    }

    /// The next notes show what fits these words, wherever it is on the page.
    fn find(&mut self, cmd: &Cmd, value: &str, whole: bool, entry: usize) {
        self.s.look = value.into();
        self.s.wide = true;
        self.extra = if whole {
            format!("The notes already show the whole page. There is nothing more about \"{value}\" on it.")
        } else {
            format!("You searched this page for \"{value}\". The notes now show what fits best.")
        };
        let say = tell(cmd, "");
        self.s.told.push(say.clone());
        self.s.did(entry, Did { say, ok: true, ..Did::default() });
    }

    /// Something only the person can know. Without an answer it ends here.
    async fn wonder(&mut self, question: &str) -> Option<End> {
        let reply = match &self.by.o.answer {
            Some(ask) => ask(question.into()).await.unwrap_or_default(),
            None => String::new(),
        };
        if reply.is_empty() {
            return Some(End { question: question.into(), ..End::no(format!("it needs to know: {question}")) });
        }
        self.s.remembered.push(format!("You asked \"{}\" and the person said: {}", js::cut(question, 100), js::cut(&reply, 300)));
        None
    }

    /// Is it really done? A second look, with the task in one hand and the page in the other.
    async fn judge(&mut self, verb: Verb, said: &str) -> Result<Option<End>> {
        // A step that needs a yes from the person, and did not get one. No other AI can help with that either.
        let no = self.s.guard.asked().into_iter().rfind(|q| !q.yes);
        let by = self.by;
        if verb == Verb::Fail {
            // Giving up is only accepted from the stronger AI.
            if !(no.is_some() && self.trouble > 0) && by.strong.is_some() && self.strong_for == 0 && !self.gave_up {
                self.gave_up = true;
                self.strong_for = 5;
                let why = js::cut(if said.is_empty() { "no reason" } else { said }, 300);
                self.extra = format!("Another AI wanted to give up here because: {why}. See if there is a way.");
                return Ok(None);
            }
            return Ok(Some(End::no(if said.is_empty() { "it gave up" } else { said })));
        }
        let end = End { ok: true, answer: said.into(), ..End::default() };
        if by.o.unchecked {
            return Ok(Some(end));
        }
        if self.doubts >= 2 {
            let why = format!("it says it is done, but the check does not agree: {}", self.missing);
            return Ok(Some(End { ok: false, sure: Some(false), why, ..end }));
        }
        let ai = by.strong.as_ref().filter(|_| self.doubts > 0).unwrap_or(&by.ai);
        let refused = no.as_ref().map_or_else(String::new, |no| {
            format!(
                "\nNOT ALLOWED: {}. This {}, and only the person can say yes to it. It was right not to look for a way around that. Set \"only_that\" to true if nothing else is missing.\n",
                no.what, no.why
            )
        });
        let text = self.evidence(said, &refused);
        let q = Question { system: CHECK.into(), schema: Some(check_schema(no.is_some())), text, ..Question::default() };
        let a = self.calls.ask(&**ai, q).await?;
        let verdict = a.json.clone().unwrap_or_default();
        let missing = verdict["missing"].as_str().unwrap_or("").to_string();
        let agrees = verdict["done"] == true;
        let said_so = if agrees { "The check agrees.".into() } else { format!("The check says: {missing}") };
        self.s.record(Entry { kind: "check".into(), said: said_so, ..heard(ai.model(), &a) });
        if agrees {
            return Ok(Some(End { sure: Some(true), ..end }));
        }
        if let Some(no) = no.filter(|_| verdict["only_that"] == true) {
            return Ok(Some(End::no(format!("this needs a yes from you: {}. It {}", no.what, no.why))));
        }
        self.doubts += 1;
        let answer = if said.is_empty() { String::new() } else { format!(" with the answer \"{}\"", js::cut(said, 160)) };
        self.extra = format!(
            "You said the task was done{answer}. A check says something is missing: {missing}\nIf you are sure that it is right, say done again."
        );
        self.s.say(Event::Info { text: format!("Not finished yet: {missing}") });
        self.missing = missing;
        Ok(None)
    }

    /// What the check gets to see
    fn evidence(&self, said: &str, refused: &str) -> String {
        let s = &self.s;
        let names: Vec<String> = s.guard.names().iter().map(|n| placeholder(n)).collect();
        let secrets = if names.is_empty() {
            String::new()
        } else {
            let names = names.join(" and ");
            format!("\nSECRETS: {names} is written here instead of the real one. The page got the real one, and nobody may see it.\n")
        };
        let told: Vec<String> = s.told.iter().enumerate().map(|(i, h)| format!("{}. {h}", i + 1)).collect();
        let told = if told.is_empty() { "nothing".into() } else { told.join("\n") };
        let remembered =
            if s.remembered.is_empty() { String::new() } else { format!("\n{}", block("REMEMBERED FROM EARLIER PAGES", &s.remembered)) };
        let answer = if said.is_empty() { "(none, it says the task is done)" } else { said };
        let page = s.text(&format!("{} {said}", s.goal), if self.doubts > 0 { 2500.0 } else { 1000.0 }, "");
        format!(
            "TASK: {}\n{secrets}{refused}\nWHAT WAS DONE:\n{told}\n{remembered}\nANSWER OF THE AGENT: {answer}\n\nTHE PAGE NOW: {} ({})\n\"\"\"\n{page}\n\"\"\"",
            s.goal,
            s.title(),
            s.url()
        )
    }

    // ----------------------------------------------------------- the known way

    /// Walks a remembered route. The AI is only asked where the website has changed or a choice has to be made.
    async fn replay(&mut self) -> Result<Option<End>> {
        let by = self.by;
        let (calls, ai) = (&self.calls, &*by.ai);
        self.hint = self.s.recall(Some(&|q| calls.small(ai, q))).await;
        let Some(way) = &self.s.way else { return Ok(None) };
        let steps = way.route.steps.len();
        self.s.say(Event::Info { text: format!("I have done this here before ({steps} {}).", if steps == 1 { "step" } else { "steps" }) });
        while let Some(halt) = self.s.walk().await? {
            if halt.why == Why::Gone || self.s.way.as_ref().is_none_or(|w| w.healed > 3) {
                return Ok(None);
            }
            // The AI does this one step, then the route goes on.
            self.order = halt.order;
            let end = self.step().await?;
            self.order.clear();
            if end.is_some() {
                return Ok(end);
            }
        }
        let Some(route) = self.s.way.as_ref().map(|w| w.route.clone()) else { return Ok(None) };
        if !route.answers {
            return Ok(self.s.arrived().then(|| End { ok: true, answer: "Done.".into(), sure: Some(true), ..End::default() }));
        }
        let last = self.s.answer();
        if let Some(last) = last.as_ref().filter(|l| l.sure) {
            // The page is the one of today, only nobody has to search it.
            let fits = route.at.and_then(|at| at.tag).is_some_and(|t| t == by.tag);
            let data = last.data.clone().filter(|_| fits);
            return Ok(Some(End { ok: true, answer: last.answer.clone(), sure: Some(true), data, ..End::default() }));
        }
        self.read(last.as_ref().map_or("", |l| &l.words)).await
    }

    /// Lets the AI do one step of the known way. It may take a few rounds until something has really happened.
    async fn step(&mut self) -> Result<Option<End>> {
        let from = self.s.acts.len();
        let looks = |v: Verb| matches!(v, Verb::Scroll | Verb::Hover | Verb::Wait | Verb::Read);
        for _ in 0..5 {
            if self.s.acts[from..].iter().any(|a| a.ok && !a.idle && !looks(a.cmd.verb)) {
                break;
            }
            if let Some(end) = self.turn(true).await? {
                return Ok(Some(end));
            }
        }
        Ok(None)
    }

    /// Lets the AI read the answer on the last page of the known way. `labels` probably stand next to it.
    async fn read(&mut self, labels: &str) -> Result<Option<End>> {
        let (s, ai) = (&self.s, &self.by.ai);
        let text = format!("TASK: {}\n\nPAGE: {}\n\"\"\"\n{}\n\"\"\"", s.goal, s.title(), s.text(&s.goal, 1500.0, labels));
        let a = self.calls.ask(&**ai, Question { system: ANSWER.into(), text, ..Question::default() }).await?;
        self.s.record(heard(ai.model(), &a));
        if a.text.contains("NOT FOUND") {
            return Ok(None);
        }
        Ok(Some(End { ok: true, answer: js::trim(&a.text).into(), sure: Some(true), read: true, ..End::default() }))
    }

    // ------------------------------------------------------------------ the end

    async fn finish(&mut self, end: End) -> Result<Finished> {
        let mut data = end.data.clone();
        if let Some(schema) = self.by.o.schema.as_ref().filter(|_| end.ok && data.is_none()) {
            let q = Question { system: FORM.into(), schema: Some(schema.clone()), text: self.facts(&end.answer), ..Question::default() };
            data = self.calls.ask(&*self.by.ai, q).await?.json;
        }
        let route = self.learn(&end, data.as_ref()).await.unwrap_or(None);
        let s = &self.s;
        let (answer, spent, ms) = (s.guard.hide(&end.answer), self.calls.spent(), s.t0.elapsed().as_millis() as u64);
        let trace = {
            let mut t = s.trace.lock().unwrap_or_else(PoisonError::into_inner);
            t.result = Some(Ended {
                ok: end.ok,
                answer: answer.clone(),
                why: Some(end.why.clone()).filter(|w| !w.is_empty()),
                data: data.clone(),
            });
            (t.spent, t.ms, t.flagged, t.asked) = (Some(spent), ms, s.guard.flagged(), s.guard.asked());
            t.clone()
        };
        s.say(Event::End { ok: end.ok, answer: answer.clone(), why: end.why.clone() });
        Ok(Finished {
            ok: end.ok,
            answer,
            why: end.why,
            question: end.question,
            data,
            sure: end.sure,
            url: s.guard.hide(&s.here.url),
            turns: self.turns,
            actions: s.acts.len(),
            spent,
            ms,
            known: s.way.is_some(),
            route,
            trace,
            acts: s.acts.clone(),
            told: s.told.clone(),
        })
    }

    /// Everything that is needed to put the answer into a form
    fn facts(&self, answer: &str) -> String {
        let s = &self.s;
        let page = s.text(&format!("{} {answer}", s.goal), 1800.0, "");
        let remembered = block("REMEMBERED", &s.remembered);
        format!("TASK: {}\nANSWER: {answer}\n{remembered}PAGE: {}\n\"\"\"\n{page}\n\"\"\"", s.goal, s.title())
    }

    async fn learn(&mut self, end: &End, data: Option<&Value>) -> Result<Option<Route>> {
        // To be stopped says nothing about the way.
        if self.by.trails.is_none() || self.s.start_url.is_empty() || self.calls.stopped() {
            return Ok(None);
        }
        if !end.ok || end.sure == Some(false) {
            self.s.failed()?;
            return Ok(None);
        }
        let found = |short: &str| Gist {
            answer: if short.is_empty() { end.answer.clone() } else { short.into() },
            data: data.cloned(),
            tag: if data.is_some() { self.by.tag.clone() } else { String::new() },
        };
        let vars = match &self.s.way {
            Some(way) if way.healed == 0 => {
                // Only what an AI has just read is news.
                let news = end.read || (data.is_some() && end.data.is_none());
                return self.s.learn(None, news.then(|| found("")).as_ref());
            }
            _ if !self.s.worth(!end.answer.is_empty()) => return Ok(None),
            Some(way) => {
                let inputs = way.inputs.iter().map(|(name, value)| Var { name: name.clone(), value: value.clone() }).collect();
                Vars { inputs, answer: way.route.answers, short: String::new() }
            }
            None => {
                let q = vars_question(&self.s.goal, &end.answer);
                read_vars(&self.calls.ask(&*self.by.ai, q.into()).await?.json.unwrap_or_default())
            }
        };
        let spent = self.calls.spent();
        let lesson = Lesson { inputs: vars.inputs, answer: vars.answer, calls: spent.calls, cost: spent.cost };
        self.s.learn(Some(&lesson), Some(&found(&vars.short)))
    }
}

/// What goes into the report about every answer of an AI
fn heard(model: &str, a: &Answer) -> Entry {
    Entry { said: a.text.clone(), model: model.into(), input: a.input, output: a.output, cost: a.cost, ms: a.ms, ..Entry::default() }
}

/// Several commands in one line
fn in_short(cmds: &[Cmd]) -> String {
    cmds.iter().map(|c| tell(c, "")).collect::<Vec<_>>().join(", ")
}

/// Small models do not always keep to the form, so a number is taken as a text and what is missing stays empty.
fn read_vars(said: &Value) -> Vars {
    let text = |v: &Value| match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        v => v.to_string(),
    };
    let inputs = said["inputs"].as_array().into_iter().flatten().map(|v| Var { name: text(&v["name"]), value: text(&v["value"]) });
    Vars { inputs: inputs.collect(), answer: said["answer"] == true, short: text(&said["short"]) }
}

/// Did a list open while typing? Then the AI has to see it before it goes on.
pub fn surprise(cmd: &Cmd, next: &Cmd, r: &Outcome, had: &HashSet<u32>) -> bool {
    if cmd.verb != Verb::Type || cmd.enter {
        return false;
    }
    let about = |n: &crate::Node| if n.n.is_empty() { AROUND.is_match(&n.guess) } else { AROUND.is_match(&n.n) };
    let mut list = r.fresh.iter().filter(|n| n.k == Kind::Control && !had.contains(&n.i) && !about(n)).peekable();
    let wanted = next.text.as_deref().filter(|t| !t.is_empty());
    list.peek().is_some() && !wanted.is_some_and(|t| list.any(|n| n.n.contains(t)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Node;
    use serde_json::json;

    #[test]
    fn a_list_that_opens_while_typing_is_a_surprise() {
        let control = |i, n: &str| Node { k: Kind::Control, i, n: n.into(), ..Node::default() };
        let typed = Cmd { i: Some(1), value: Some("Lis".into()), ..Cmd::new(Verb::Type) };
        let click = |text: &str| Cmd { text: Some(text.into()), ..Cmd::new(Verb::Click) };
        let r = |fresh: Vec<Node>| Outcome { ok: true, fresh, ..Outcome::default() };
        let had = HashSet::from([1, 2]);
        let list = r(vec![control(3, "Lisbon, Portugal")]);
        assert!(surprise(&typed, &click("Search"), &list, &had));
        assert!(!surprise(&typed, &click("Lisbon"), &list, &had), "the AI expected it");
        assert!(!surprise(&typed, &click("Search"), &r(vec![control(3, "Clear"), control(2, "Lisbon")]), &had));
        assert!(!surprise(&Cmd { enter: true, ..typed.clone() }, &click("Search"), &list, &had));
        assert!(!surprise(&click("x"), &click("Search"), &list, &had));
    }

    #[test]
    fn the_result_as_json_looks_as_it_always_did() {
        let route = Some(Route { goal: "Find {what}".into(), ..Route::default() });
        let f =
            Finished { ok: true, answer: "42".into(), sure: Some(true), url: "https://a.example/".into(), route, ..Finished::default() };
        let keys: Vec<String> = serde_json::to_value(&f).unwrap().as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, ["ok", "answer", "sure", "url", "turns", "actions", "spent", "ms", "known", "route"]);
        assert_eq!(serde_json::to_value(&f).unwrap()["route"], "Find {what}");
        assert_eq!(serde_json::to_value(Finished::default()).unwrap()["route"], Value::Null);
    }

    #[test]
    fn a_form_has_a_name_of_its_own() {
        // Taken from version 1: createHash('sha256').update(JSON.stringify(schema)).digest('hex').slice(0, 12)
        assert_eq!(tag_of(&json!({ "type": "object" })), "a2c799262a3c");
    }

    #[test]
    fn reads_what_small_models_write() {
        let vars = read_vars(&json!({ "inputs": [{ "name": "guests", "value": 3 }, { "name": "city", "value": "Oslo" }], "answer": true }));
        assert_eq!(vars.inputs[0], Var { name: "guests".into(), value: "3".into() });
        assert_eq!((vars.inputs.len(), vars.answer, vars.short.as_str()), (2, true, ""));
        assert_eq!(read_vars(&Value::Null), Vars::default());
    }
}
