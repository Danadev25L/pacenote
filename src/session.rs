//! One visit to the web: the page, what was done on it, and the memory of earlier visits.
//!
//! There is no AI in here. The agent (agent.rs) thinks for itself, the MCP server (mcp.rs)
//! lets another AI think. Both drive through this, so both remember the way.

use crate::act::{Aid, Hands, Outcome};
use crate::engine::{Page, Settle};
use crate::guard::Guard;
use crate::notes::{Notes, notes, row_label};
use crate::outline::{Outline, outline};
use crate::place::{Asked, Reread, Spot, remember, reread};
use crate::rank::{Ask, Past, signs};
use crate::read::passages;
use crate::say::tell;
use crate::trace::{Did, Entry, Trace};
use crate::trail::{
    Act, AskSmall, Inputs, Print, Recall, Route, Run, Site, Step, Trails, Var, begins, essence, explained, fill_in, level, local, path_of,
    place, safe, slots, spot, unique,
};
use crate::{Cmd, Kind, Node, Result, Snap, Target, Verb, Where, js};
use regex::Regex;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashSet};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};
use url::Url;

/// What is going on, for whoever watches
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// a page is about to be opened
    Open {
        url: String,
    },
    /// a command was carried out
    Act {
        ok: bool,
        idle: bool,
        text: String,
    },
    Info {
        text: String,
    },
    /// an AI has decided what to do next
    Think {
        turn: u32,
        model: String,
        tokens: u64,
        text: String,
    },
    End {
        ok: bool,
        answer: String,
        why: String,
    },
}

pub type On = Arc<dyn Fn(Event) + Send + Sync>;

/// What a session begins with
#[derive(Clone, Default)]
pub struct Visit {
    pub goal: String,
    /// the address the person has named, if there is one. Only for the report
    pub start: String,
    pub guard: Arc<Guard>,
    /// the memory, or nothing to do without one
    pub trails: Option<Trails>,
    pub on: Option<On>,
}

/// A remembered way that is being walked
#[derive(Clone, Debug)]
pub struct Way {
    pub route: Route,
    /// the values of today
    pub inputs: Inputs,
    /// does it begin on the page we are on, or where it began the first time?
    pub here: bool,
    /// the next step
    pub k: usize,
    /// how often the website had changed
    pub healed: u32,
    /// how often the AI had to choose
    pub asked: u32,
}

/// Why the known way has stopped
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// the next step was a choice for that day
    Choose,
    /// the website has changed
    Lost,
    /// there is no such page for the values of today
    Gone,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Halt {
    pub why: Why,
    /// what the AI is told to do now
    pub order: String,
}

/// What can change about a task, and what it has cost
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lesson {
    pub inputs: Vec<Var>,
    /// was something to be found out?
    pub answer: bool,
    pub calls: u32,
    pub cost: f64,
}

/// What an AI has read on the last page, as short as possible
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gist {
    pub answer: String,
    pub data: Option<Value>,
    /// which form `data` has
    pub tag: String,
}

pub struct Session {
    pub page: Page,
    pub hands: Hands,
    pub guard: Arc<Guard>,
    pub trails: Option<Trails>,
    pub goal: String,
    /// the page as last read, empty if none is open yet
    pub snap: Arc<Snap>,
    pub here: Where,
    /// where the task began. Empty as long as no page is open, whoever opens the first one sets it
    pub start_url: String,
    /// the history for the machine
    pub acts: Vec<Act>,
    /// the history in words
    pub told: Vec<String>,
    /// the history for the ranking
    pub facts: Vec<Past>,
    /// what the AI wants to remember from earlier pages
    pub remembered: Vec<String>,
    /// what the AI wants to see next
    pub look: String,
    /// after `find`: more of the page than usual
    pub wide: bool,
    /// the signs of the page before the last command
    pub before: Option<HashSet<String>>,
    /// the page before the last command
    pub old: Option<Arc<Snap>>,
    /// the known way, if there is one
    pub way: Option<Way>,
    pub t0: Instant,
    /// Shared, so that a report can be written at any time
    pub trace: Arc<Mutex<Trace>>,
    on: Option<On>,
}

/// Tasks whose right answer depends on what the page shows today
static DEPENDS: LazyLock<Regex> = LazyLock::new(|| {
    let words = r"\b(\w{3,}est|first|last|latest|newe?r?|best|top|most|least|any|some|random|today'?s?|tomorrow|now|current(ly)?|next|recent|available|under|over|below|above|between|than)\b";
    js::re(words, "i")
});

/// Can this be ticked?
fn tick(n: &Node) -> bool {
    let role = matches!(n.r.as_str(), "checkbox" | "radio" | "switch" | "menuitemcheckbox" | "menuitemradio");
    // A switch that is only drawn has no name and no role.
    role || (n.n.is_empty() && (n.guess == "switch" || n.guess.ends_with(" switch")))
}

fn is_on(n: &Node) -> bool {
    n.is("checked") || n.is("on") || n.is("selected")
}

/// A title without its numbers, because they change from day to day.
fn calm(title: &str) -> String {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| js::re(r"\d+", ""));
    js::trim(&NUMBER.replace_all(title, "#").to_lowercase()).to_string()
}

/// Does the value of an input differ from the first time?
fn differs(k: &str, now: &Inputs, first: &Inputs) -> bool {
    let value = |l: &Inputs| l.get(k).map(|v| v.to_lowercase()).unwrap_or_default();
    value(now) != value(first)
}

fn words(name: &str) -> usize {
    static SPACES: LazyLock<Regex> = LazyLock::new(|| js::re(r"\s+", ""));
    SPACES.split(name).count()
}

/// A step of a route with the values of today, and the name of what it is about
fn command(step: &Step, inputs: &Inputs) -> (Cmd, String) {
    let value = step.value.as_ref().map(|v| fill_in(v, inputs));
    let name = step.print.as_ref().map(|p| if p.name.is_empty() { &p.text } else { &p.name });
    (Cmd { value, enter: step.enter, ..Cmd::new(step.verb) }, name.map(|n| fill_in(n, inputs)).unwrap_or_default())
}

/// The steps of a route in words
pub fn steps(route: &Route, inputs: &Inputs) -> Vec<String> {
    let say = |step| {
        let (cmd, name) = command(step, inputs);
        tell(&cmd, &name)
    };
    route.steps.iter().map(say).collect()
}

/// What speaks against a way with these values, if anything does
pub fn objection(route: &Route, inputs: &Inputs) -> Option<String> {
    let first = |k: &String| route.inputs.get(k).cloned().unwrap_or_default();
    let missing: Vec<String> = slots(&route.goal).into_iter().filter(|k| inputs.get(k).is_none_or(String::is_empty)).collect();
    if !missing.is_empty() {
        let (names, values): (Vec<String>, Vec<String>) = missing.iter().map(|k| (format!("{k}=..."), first(k))).unzip();
        return Some(format!("Say also what to use for: {} (last time: {})", names.join("; "), values.join("; ")));
    }
    if safe(route, inputs) {
        return None;
    }
    let fixed: Vec<String> = route.fixed.iter().map(|k| format!("{k}={}", first(k))).collect();
    Some(format!("This way only works for {}.", fixed.join("; ")))
}

impl Way {
    /// Did it end where it ended back then, without anybody having to think?
    pub fn arrived(&self, start_url: &str, now: &Where) -> bool {
        let Way { route, inputs, .. } = self;
        let end = |inputs: &Inputs| fill_in(&route.end.path, inputs);
        let start = joined(start_url, &fill_in(&route.start, &route.inputs));
        let stays = level(&path_of(&start)) == level(&end(&route.inputs));
        let end = if self.here && stays { path_of(start_url) } else { end(inputs) };
        self.healed == 0
            && self.asked == 0
            && level(&path_of(&now.url)) == level(&end)
            && calm(&now.title) == calm(&fill_in(&route.end.title, inputs))
    }
}

/// What came of a remembered step
enum Again {
    /// there was nothing to do
    Skip,
    /// its control is not there
    Missing,
    Done(Box<Outcome>),
}

impl Session {
    pub fn new(page: Page, o: Visit) -> Session {
        let trace = Trace {
            goal: o.goal.clone(),
            start: o.start,
            began: js::iso(SystemTime::now()),
            browser: page.browser().kind(),
            ..Trace::default()
        };
        Session {
            hands: Hands::new(page.clone(), Some(o.guard.clone())),
            page,
            guard: o.guard,
            trails: o.trails,
            goal: o.goal,
            snap: Arc::default(),
            here: Where::default(),
            start_url: String::new(),
            acts: Vec::new(),
            told: Vec::new(),
            facts: Vec::new(),
            remembered: Vec::new(),
            look: String::new(),
            wide: false,
            before: None,
            old: None,
            way: None,
            t0: Instant::now(),
            trace: Arc::new(Mutex::new(trace)),
            on: o.on,
        }
    }

    fn trace(&self) -> MutexGuard<'_, Trace> {
        self.trace.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Says what the task is, if that was not known at the beginning.
    pub fn aim(&mut self, goal: &str) {
        self.goal = goal.into();
        self.trace().goal = goal.into();
    }

    /// Tells whoever watches.
    pub fn say(&self, e: Event) {
        if let Some(on) = &self.on {
            on(e);
        }
    }

    /// Reads the page as it is now.
    pub async fn see(&mut self) -> Result<()> {
        self.snap = self.hands.look().await?;
        self.here = self.page.here().await?;
        Ok(())
    }

    /// The website we are on, as the memory calls it
    fn host(&self) -> String {
        place(&self.here.url)
    }

    /// The notes about this page. `budget` is in tokens, `notes::BUDGET` is the usual one.
    pub fn view(&self, budget: f64) -> Notes {
        let useful = |site: &mut Site| site.used.iter().filter(|(_, n)| **n > 0).map(|(k, _)| k.clone()).collect();
        let known: Option<HashSet<String>> = self.trails.as_ref().map(|t| t.change(&self.host(), useful));
        let ask = Ask {
            goal: &self.goal,
            look: &self.look,
            history: &self.facts,
            before: self.before.as_ref().filter(|_| !self.wide),
            known: known.as_ref(),
            budget: Some(budget * if self.wide { 1.4 } else { 1.0 }),
            model: None,
        };
        notes(&self.snap, &ask)
    }

    /// What the page shows about a question, with secrets taken out.
    pub fn text(&self, question: &str, budget: f64, labels: &str) -> String {
        self.guard.hide(&passages(&self.snap, question, budget, labels))
    }

    pub fn title(&self) -> String {
        self.guard.hide(&self.here.title)
    }
    pub fn url(&self) -> String {
        self.guard.hide(&self.here.url)
    }

    /// Writes one step into the report. Number, address, title and time come by themselves. Returns its place, for `did`.
    pub fn record(&mut self, entry: Entry) -> usize {
        let (url, title, at) = (self.url(), self.title(), self.t0.elapsed().as_millis() as u64);
        let mut trace = self.trace();
        let place = trace.steps.len();
        trace.steps.push(Entry { n: place + 1, url, title, at, ..entry });
        place
    }

    /// Adds what was done to a step of the report.
    pub fn did(&mut self, entry: usize, did: Did) {
        if let Some(e) = self.trace().steps.get_mut(entry) {
            e.did.push(did);
        }
    }

    /// Was this a free choice from what the page showed, such as one offer out of many?
    /// Returns the name of what was chosen, or nothing if it was a fixed part of the website.
    pub fn choice(&self, node: &Node) -> String {
        choice(&self.snap, &self.goal, node)
    }

    /// Enter sends a form. An AI that goes on filling in the same form did not mean that.
    pub async fn meant(&self, cmd: &Cmd, next: Option<&Cmd>) -> Cmd {
        let named = |text: &str| self.snap.nodes.iter().find(|n| n.k == Kind::Control && n.n == text).map(|n| n.i);
        let number = |c: &Cmd| c.i.or_else(|| named(c.text.as_deref()?)).filter(|i| *i > 0);
        let next = next.filter(|n| cmd.enter && matches!(n.verb, Verb::Type | Verb::Select | Verb::Click));
        let mates = match (number(cmd), next.and_then(number)) {
            (Some(i), Some(j)) => self.page.call("mates", json!([i, j])).await.is_ok_and(|x| x == true),
            _ => false,
        };
        Cmd { enter: cmd.enter && !mates, ..cmd.clone() }
    }

    /// Carries out one command and writes down everything about it.
    pub async fn act(&mut self, cmd: &Cmd, view: Option<&Notes>) -> Result<Outcome> {
        let (snap, old) = (self.snap.clone(), self.old.clone());
        let mut r = self.hands.act(cmd, &snap, Aid { chance: view.map(|v| &v.chance), old: old.as_deref() }).await?;
        let act = self.written(cmd, &r);
        self.acts.push(act);
        let mut told = self.guard.hide(&r.say);
        if r.ok && !matches!(cmd.verb, Verb::Read | Verb::Wait) {
            self.facts.push(fact(cmd, r.node.as_ref()));
            self.before = Some(signs(&snap));
            self.old = Some(snap);
        }
        self.snap = r.snap.clone();
        self.here = r.here.clone();
        // A redirect may have led somewhere the agent must not be.
        if let Some(off) = self.guard.address(&self.here.url).filter(|_| r.moved) {
            let _ = self.page.history(-1).await;
            self.see().await?;
            r.ok = false;
            self.last_failed();
            told += &format!(", but {off}, so I went back");
        }
        self.told.push(told.clone());
        self.say(Event::Act { ok: r.ok, idle: r.idle, text: told });
        Ok(r)
    }

    fn last_failed(&mut self) {
        if let Some(a) = self.acts.last_mut() {
            a.ok = false;
        }
    }

    /// What was done, for the machine. `self.snap` is still the page before it.
    fn written(&self, cmd: &Cmd, r: &Outcome) -> Act {
        let mut act = Act {
            ok: r.ok,
            idle: r.idle,
            moved: r.moved,
            print: r.print.clone(),
            to: r.to.clone(),
            url: self.here.url.clone(),
            led: r.here.url.clone(),
            status: r.here.status,
            ..Act::new(cmd.clone())
        };
        let Some(node) = &r.node else { return act };
        let o = outline(&self.snap);
        act.top = o.nodes.iter().position(|n| n.i == node.i).is_some_and(|at| o.info[at].top);
        if r.ok {
            act.choice = chosen(node, &o, DEPENDS.is_match(&self.goal));
        }
        // What stood in the field before something was typed into it.
        if cmd.verb == Verb::Type && matches!(node.r.as_str(), "textbox" | "searchbox" | "combobox" | "spinbutton" | "password") {
            act.had = Some(node.v.clone());
        }
        if let Some(now) = r.snap.nodes.iter().find(|n| n.i == node.i).filter(|_| tick(node)) {
            act.state = if is_on(now) { "on" } else { "off" }.into();
        }
        let Node { k, r, n, guess, t, i, .. } = node.clone();
        act.node = Some(Node { k, r, n, guess, t, i, ..Node::default() });
        act
    }

    // ------------------------------------------------------------- the known way

    /// Is there a route for this task? Sets `way` if so. Otherwise it returns a hint about a similar task, if there is one.
    /// `ask` is an AI for tasks that are only phrased differently.
    pub async fn recall(&mut self, ask: Option<AskSmall<'_>>) -> String {
        self.way = None;
        let Some(trails) = self.trails.clone() else { return String::new() };
        let host = self.host();
        let found = match (trails.matches(&host, &self.goal), ask) {
            (Some(hit), _) => Recall::Hit(hit),
            // Without an answer of the AI the task is simply a new one.
            (None, Some(ask)) => trails.recall(&host, &self.goal, ask).await.unwrap_or(Recall::Nothing),
            (None, None) => Recall::Nothing,
        };
        let like = match found {
            Recall::Nothing => return String::new(),
            Recall::Near(route) => route,
            Recall::Hit(hit) => {
                let from = if hit.safe { begins(&hit.route, &hit.inputs, &local(&self.start_url), &self.goal) } else { None };
                if let Some(here) = from {
                    self.way = Some(Way { route: hit.route, inputs: hit.inputs, here, k: 0, healed: 0, asked: 0 });
                    return String::new();
                }
                hit.route
            }
        };
        let went = steps(&like, &like.inputs).join(", ");
        format!("A similar task was done here before: \"{}\". It went like this: {went}.", like.goal)
    }

    /// Other tasks that were done on this website and sound like this one. Version 1 took 3 when nothing was said.
    pub fn like(&self, max: usize) -> Vec<Route> {
        let Some(trails) = self.trails.as_ref().filter(|_| !self.goal.is_empty()) else { return Vec::new() };
        let mut near = trails.near(&self.host(), &self.goal);
        near.truncate(max);
        near
    }

    /// Takes a way that somebody has chosen for this task, with the values of today. Returns what speaks against it, if anything does.
    pub fn take(&mut self, route: &Route, inputs: &Inputs) -> Option<String> {
        if let Some(no) = objection(route, inputs) {
            return Some(no);
        }
        // Next time the words of today are enough to find it.
        if let Some(trails) = &self.trails {
            trails.alias(&self.host(), route, &self.goal, inputs);
        }
        self.aim(&fill_in(&route.goal, inputs));
        let here = begins(route, inputs, &local(&self.start_url), &self.goal) == Some(true);
        self.way = Some(Way { route: route.clone(), inputs: inputs.clone(), here, k: 0, healed: 0, asked: 0 });
        None
    }

    /// Walks the known way as far as nobody has to think. Returns nothing at its end, or why it has stopped.
    pub async fn walk(&mut self) -> Result<Option<Halt>> {
        let Some(Way { route, inputs, here, k, .. }) = self.way.clone() else { return Ok(None) };
        if k == 0 && !self.begin(&route, &inputs, here).await? {
            return Ok(Some(Halt { why: Why::Gone, order: String::new() }));
        }
        let others = route.inputs.keys().any(|k| differs(k, &inputs, &route.inputs));
        for (k, step) in route.steps.iter().enumerate().skip(k) {
            self.on_way(|way| way.k = k + 1);
            // Written down like a wait of the AI. So a way that has to be learned anew stays as patient, whoever does the step now.
            if step.slow {
                self.acts.push(Act { url: self.here.url.clone(), ..Act::new(Cmd::new(Verb::Wait)) });
            }
            let (cmd, name) = command(step, &inputs);
            // An address with a number that nobody has mentioned belongs to the values of the first time.
            let strange = step.verb == Verb::Open && others && !explained(step.value.as_deref().unwrap_or_default(), &self.goal);
            if step.choose || strange || step.part.iter().any(|x| differs(x, &inputs, &route.inputs)) {
                self.on_way(|way| way.asked += 1);
                let order = format!(
                    "This task was done here before. Back then the next step was: {}. That was a choice for that day. Do the step that is right for the task now, and only this one step.",
                    tell(&cmd, &name)
                );
                return Ok(Some(Halt { why: Why::Choose, order }));
            }
            if self.done_again(step, &cmd, &name, &inputs).await? {
                continue;
            }
            self.on_way(|way| way.healed += 1);
            self.say(Event::Info { text: format!("The website has changed at step {}, so the AI has a look.", k + 1) });
            let order = format!(
                "This task was done here before. Back then the next step was: {}. That did not work now, the website may have changed. If the step still makes sense, find out how to do it now, and do only this one step.",
                tell(&cmd, &name)
            );
            return Ok(Some(Halt { why: Why::Lost, order }));
        }
        self.on_way(|way| way.route.uses += 1);
        self.on_route(|route| route.uses += 1);
        Ok(None)
    }

    fn on_way(&mut self, f: impl FnOnce(&mut Way)) {
        if let Some(way) = &mut self.way {
            f(way);
        }
    }

    /// Changes the known way in the memory, too. `Way` only has a copy of it.
    fn on_route(&self, f: impl FnOnce(&mut Route)) {
        if let (Some(way), Some(trails)) = (&self.way, &self.trails) {
            trails.change(&place(&self.start_url), |site| site.find(&way.route).map(f));
        }
    }

    /// Goes to where the known way begins. Without such a page for the values of today it goes back and forgets the way.
    async fn begin(&mut self, route: &Route, inputs: &Inputs, here: bool) -> Result<bool> {
        let to = if here { self.start_url.clone() } else { joined(&self.here.url, &fill_in(&route.start, inputs)) };
        let away = if here { !self.acts.is_empty() } else { local(&to) != local(&self.here.url) };
        if away {
            self.page.goto(&to).await?;
            self.see().await?;
        }
        if here || self.here.status.is_none_or(|s| s < 400) {
            return Ok(true);
        }
        self.page.goto(&self.start_url).await?;
        self.see().await?;
        self.way = None;
        Ok(false)
    }

    /// Repeats a remembered step and writes it into the report. Returns whether the way can go on.
    async fn done_again(&mut self, step: &Step, cmd: &Cmd, name: &str, inputs: &Inputs) -> Result<bool> {
        let r = match self.repeat(step, cmd, inputs).await? {
            Again::Skip => return Ok(true),
            Again::Missing => {
                let role = step.print.as_ref().map_or("", |p| p.role.as_str());
                let say = format!("could not find \"{}\"", if name.is_empty() { role } else { name });
                self.record(known(Did { say, ..Did::default() }));
                return Ok(false);
            }
            Again::Done(r) => r,
        };
        let say = self.told.last().cloned().unwrap_or_default();
        self.record(known(Did { say, ok: r.ok, idle: r.idle, i: r.node.as_ref().map(|n| n.i) }));
        let error = r.ok && r.moved && !step.err && self.here.status.is_some_and(|s| s >= 400);
        if error {
            self.last_failed();
            let _ = self.page.history(-1).await;
            self.see().await?;
        }
        Ok(r.ok && !error && !(r.idle && step.verb == Verb::Click))
    }

    /// Repeats one remembered step without asking.
    async fn repeat(&mut self, step: &Step, cmd: &Cmd, inputs: &Inputs) -> Result<Again> {
        let Some(print) = &step.print else { return Ok(Again::Done(Box::new(self.act(cmd, None).await?))) };
        let t0 = Instant::now();
        let mut found = self.both(print, step.to.as_ref(), inputs).await?;
        let mut tries = 1;
        while found.is_none() && !step.maybe && (tries < 3 || (step.slow && self.hopes(t0.elapsed()).await?)) {
            if step.slow {
                self.page.rest(300).await?;
            }
            self.page.settle(Settle { timeout: 1500, idle: 400, load: false }).await?;
            self.see().await?;
            found = self.both(print, step.to.as_ref(), inputs).await?;
            tries += 1;
        }
        // A cookie banner that does not come back is no problem.
        let Some((i, on, to)) = found else { return Ok(if step.maybe { Again::Skip } else { Again::Missing }) };
        // A box that is already ticked must not be clicked again.
        if !step.state.is_empty() && step.verb == Verb::Click && (step.state == "on") == on {
            return Ok(Again::Skip);
        }
        let to = to.map(|i| Target { i: Some(i), text: None });
        Ok(Again::Done(Box::new(self.act(&Cmd { i: Some(i), to, ..cmd.clone() }, None).await?)))
    }

    /// The control of a remembered step, whether it is ticked, and where it is to be dragged to. Nothing if one of the two is not there.
    async fn both(&self, print: &Print, to: Option<&Print>, inputs: &Inputs) -> Result<Option<(u32, bool, Option<u32>)>> {
        let Some((i, on)) = self.find(print, inputs).await? else { return Ok(None) };
        let Some(to) = to else { return Ok(Some((i, on, None))) };
        Ok(self.find(to, inputs).await?.map(|(to, _)| (i, on, Some(to))))
    }

    async fn find(&self, print: &Print, inputs: &Inputs) -> Result<Option<(u32, bool)>> {
        let by_path = if print.css.is_empty() { Value::Null } else { self.page.call("locate", json!([print.css])).await? };
        let by_path = by_path.as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or_default();
        Ok(spot(print, &self.snap, inputs, by_path).map(|n| (n.i, is_on(n))))
    }

    /// Where somebody had to wait the first time, it may take a while again. Is it worth to go on waiting after so long?
    /// Not if the page has settled on something else: there is something to use, and for a while nothing has changed or loaded.
    /// With nothing to use it may still be checking its visitor, and from outside that can look like a standstill.
    async fn hopes(&self, waited: Duration) -> Result<bool> {
        // Some requests never get an answer, so an open one does not count for ever.
        let open = self.page.requests().iter().any(|r| r.status.is_none() && !r.failed);
        let idle = if open { 15_000 } else { 8_000 };
        if waited >= Duration::from_secs(30) || waited < Duration::from_millis(idle) {
            return Ok(waited < Duration::from_secs(30));
        }
        let empty = !self.snap.nodes.iter().any(|n| n.k == Kind::Control);
        Ok(empty || !self.page.settle(Settle { timeout: 100, idle, load: false }).await?)
    }

    /// At the end of the known way: the answer, read where it stood last time, without an AI.
    pub fn answer(&mut self) -> Option<Reread> {
        let way = self.way.as_ref()?;
        let r = reread(&self.snap, way.route.at.as_ref()?, &self.goal, &way.inputs);
        if r.sure {
            let place = if r.place.is_empty() { String::new() } else { format!(", {}", r.place) };
            let say = self.guard.hide(&format!("read \"{}\" where the answer stood last time{place}", r.answer));
            self.record(known(Did { say, ok: true, idle: false, i: r.i }));
        }
        Some(r)
    }

    /// Did the known way end where it ended back then, without anybody having to think?
    pub fn arrived(&self) -> bool {
        self.way.as_ref().is_some_and(|way| way.arrived(&self.start_url, &self.here))
    }

    // ------------------------------------------------------------------ learning

    /// Writes down that the known way was used.
    pub fn keep(&self) -> Result<()> {
        self.trails.as_ref().map_or(Ok(()), |trails| trails.save(&place(&self.start_url)))
    }

    /// Is there anything worth remembering? `asks`: the task was a question, and there is an answer.
    pub fn worth(&self, asks: bool) -> bool {
        self.trails.is_some() && !self.start_url.is_empty() && (asks || !essence(&self.acts, asks).is_empty())
    }

    /// A route that led nowhere. The second time it is forgotten.
    pub fn failed(&mut self) -> Result<()> {
        let (Some(way), Some(trails)) = (&mut self.way, &self.trails) else { return Ok(()) };
        let host = place(&self.start_url);
        way.route.fails += 1;
        trails.change(&host, |site| site.find(&way.route).map(|r| r.fails = way.route.fails));
        if way.route.fails > 1 {
            trails.forget(&host, &way.route);
        }
        trails.save(&host)
    }

    /// Remembers how it was done, and where the answer stood. Without a `lesson` only the use of the known route counts.
    pub fn learn(&mut self, lesson: Option<&Lesson>, found: Option<&Gist>) -> Result<Option<Route>> {
        let Some(trails) = self.trails.clone() else { return Ok(None) };
        let host = place(&self.start_url);
        for act in self.acts.iter().filter(|a| a.ok && !a.idle) {
            trails.used(&place(&act.url), std::slice::from_ref(act));
        }
        let new = match lesson {
            Some(lesson) => self.learned(&trails, &host, lesson, found),
            None => {
                self.renew(found);
                None
            }
        };
        let mut hosts = vec![host];
        hosts.extend(self.acts.iter().map(|a| place(&a.url)));
        for host in unique(hosts) {
            trails.save(&host)?;
        }
        Ok(new)
    }

    /// The way of today takes the place of the one that was known.
    fn learned(&self, trails: &Trails, host: &str, lesson: &Lesson, found: Option<&Gist>) -> Option<Route> {
        let was = self.way.as_ref().map(|way| &way.route);
        if let Some(was) = was {
            trails.forget(host, was);
        }
        let run = Run {
            goal: &self.goal,
            start: &local(&self.start_url),
            acts: &self.acts,
            url: &self.here.url,
            title: &self.here.title,
            snap: Some(&self.snap),
            answers: lesson.answer,
            answer: found.map_or("", |f| &f.answer),
            data: found.and_then(|f| f.data.as_ref()),
            tag: found.map_or("", |f| &f.tag),
            old: was.and_then(|r| r.at.as_ref()),
            vars: &lesson.inputs,
            cost: lesson.cost,
            calls: lesson.calls,
        };
        let mut new = trails.learn(host, run)?;
        let names = |r: &Route| slots(&r.goal).into_iter().collect::<BTreeSet<String>>();
        if let Some(was) = was.filter(|was| names(was) == names(&new)) {
            new.also = was.also.clone();
        }
        new.at = new.at.and_then(|at| self.without_secrets(at));
        trails.change(host, |site| site.find(&new).map(|r| r.clone_from(&new)));
        Some(new)
    }

    /// Where the answer stood this time. Without news it only takes out what has become a secret since then.
    fn renew(&mut self, found: Option<&Gist>) {
        let Some(way) = &self.way else { return };
        let old = way.route.at.as_ref();
        let asked = |f: &Gist| {
            remember(&self.snap, &f.answer, Asked { goal: &self.goal, inputs: Some(&way.inputs), data: f.data.as_ref(), tag: &f.tag, old })
        };
        let at = found.map_or_else(|| old.cloned(), asked).and_then(|at| self.without_secrets(at));
        self.on_route(|route| route.at = at.clone());
        self.on_way(|way| way.route.at = at);
    }

    /// Pages may show a password. It must not end up in a file.
    fn without_secrets(&self, at: Spot) -> Option<Spot> {
        let text = serde_json::to_string(&at).ok()?;
        let hidden = self.guard.hide(&text);
        if hidden == text { Some(at) } else { serde_json::from_str(&hidden).ok() }
    }
}

/// An address as seen from a page
fn joined(from: &str, to: &str) -> String {
    Url::parse(from).and_then(|url| url.join(to)).map_or_else(|_| to.to_string(), String::from)
}

/// An entry of the report for a step that was walked by heart
fn known(did: Did) -> Entry {
    Entry { kind: "known".into(), did: vec![did], ..Entry::default() }
}

/// One command, for the ranking of the next page
fn fact(cmd: &Cmd, node: Option<&Node>) -> Past {
    let name = |n: &Node| [&n.n, &n.t, &n.guess].into_iter().find(|x| !x.is_empty()).cloned();
    Past {
        role: node.map(|n| n.r.clone()).unwrap_or_default(),
        name: node.and_then(name).unwrap_or_default(),
        i: node.map_or(0, |n| n.i),
        value: cmd.value.clone().unwrap_or_default(),
        kind: Some(cmd.verb),
    }
}

/// The same as `Session::choice`, without a session
pub fn choice(snap: &Snap, goal: &str, node: &Node) -> String {
    chosen(node, &outline(snap), DEPENDS.is_match(goal))
}

/// `depends`: the right answer to the task depends on what the page shows today.
fn chosen(node: &Node, o: &Outline, depends: bool) -> String {
    let Some(at) = o.nodes.iter().position(|n| n.i == node.i) else { return String::new() };
    let info = &o.info[at];
    let fixed = |r: usize| matches!(o.nodes[r].r.as_str(), "navigation" | "banner" | "contentinfo" | "search");
    if info.region.is_some_and(fixed) {
        return String::new();
    }
    let name = if node.n.is_empty() { &node.t } else { &node.n };
    if let (Some(item), Some(list)) = (info.item, info.list) {
        let rows = o.nodes.iter().zip(&o.info).filter(|(n, i)| n.r == "item" && i.list == Some(list)).count();
        // A list of single short links is a menu.
        let alone = o.nodes.iter().zip(&o.info).filter(|(n, i)| i.item == Some(item) && n.k != Kind::Box).count() <= 1;
        if rows >= 3 && !(alone && words(name) <= 3 && !depends) {
            let title = row_label(o, item, None).first().map_or(name.as_str(), |k| o.nodes[*k].said());
            return if title.is_empty() { name.clone() } else { title.to_string() };
        }
    }
    if node.k == Kind::Control && node.r == "button" {
        return String::new();
    }
    let like = o.nodes.iter().filter(|n| n.k == node.k && n.r == node.r && n.x == node.x).count();
    let many = like >= if node.x.is_empty() { 8 } else { 3 };
    if many && (depends || words(name) > 3) { name.clone() } else { String::new() }
}
