//! How likely is it that this control is the one needed next?
//!
//! Every control gets a list of plain facts (does its name appear in the goal, is it new
//! since the last look, is it a field in the main form ...). A small model, trained on
//! recorded tasks from real websites, turns the facts into a chance. No AI call, no network.

use crate::js;
use crate::model::Model;
use crate::outline::{Info, Outline, text_below};
use crate::types::{Kind, Node, Snap, Verb};
use crate::words::{close, code_keys, groups, keys, words};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

/// All facts, in the order in which they are added up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fact {
    NameInGoal,
    GoalInName,
    Phrase,
    AroundInGoal,
    HintInGoal,
    OptionInGoal,
    ValueInGoal,
    NameInLook,
    LookInName,
    AroundInLook,
    HintInLook,
    LookRole,
    Typed,
    // Of these ten, exactly one is true.
    Field,
    Pick,
    Button,
    Link,
    Tick,
    Opt,
    Tab,
    Clickable,
    Text,
    Heading,
    OnTop,
    BehindTop,
    Form,
    Search,
    Main,
    Nav,
    Banner,
    Aside,
    Footer,
    Order,
    FirstScreen,
    FarDown,
    Short,
    Long,
    NoName,
    Twins,
    Disabled,
    Hover,
    Filled,
    Done,
    Go,
    GoAfterField,
    Used,
    NearLast,
    AfterLast,
    SameBox,
    NextField,
    Fresh,
    FreshOpt,
    FreshAfterField,
    InItem,
    Nested,
    Home,
    Number,
    EmptyField,
    Crowd,
    MenuCrowd,
    Known,
    Bias,
}

/// How many facts there are
pub const FACTS: usize = Fact::Bias as usize + 1;

/// One thing that was done before: `history` in version 1. What is not known stays empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Past {
    pub role: String,
    pub name: String,
    pub i: u32,
    pub value: String,
    pub kind: Option<Verb>,
}

/// What is wanted from a page, and what was done before.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ask<'a> {
    pub goal: &'a str,
    /// what the AI said it wants to see next
    pub look: &'a str,
    pub history: &'a [Past],
    /// the signs of the page before, to know what is new
    pub before: Option<&'a HashSet<String>>,
    /// `role|name` of the controls that were useful here before
    pub known: Option<&'a HashSet<String>>,
    /// tokens, `notes::BUDGET` if nothing is said
    pub budget: Option<f64>,
    pub model: Option<&'a Model>,
}

/// The facts about one control, text or heading.
#[derive(Clone, Debug)]
pub struct Row {
    pub at: usize,
    pub f: [f64; FACTS],
}

fn is_field(role: &str) -> bool {
    let all = ["textbox", "searchbox", "password", "spinbutton", "slider", "date", "time", "datetime", "month", "week", "color", "file"];
    all.contains(&role)
}

fn is_pick(role: &str) -> bool {
    role == "combobox" || role == "listbox"
}

fn kind(n: &Node) -> Fact {
    match (n.k, n.r.as_str()) {
        (Kind::Text, _) => Fact::Text,
        (Kind::Heading, _) => Fact::Heading,
        (_, r) if is_field(r) => Fact::Field,
        (_, r) if is_pick(r) => Fact::Pick,
        (_, "checkbox" | "radio" | "switch" | "menuitemcheckbox" | "menuitemradio") => Fact::Tick,
        (_, "option" | "menuitem" | "treeitem" | "gridcell") => Fact::Opt,
        (_, "tab") => Fact::Tab,
        (_, "link") => Fact::Link,
        (_, "button") => Fact::Button,
        _ => Fact::Clickable,
    }
}

/// The kind of thing somebody means with a word such as "dropdown"
fn meant(word: &str) -> Option<Fact> {
    Some(match word {
        "button" => Fact::Button,
        "link" => Fact::Link,
        "field" | "input" | "box" | "textbox" | "date" => Fact::Field,
        "dropdown" | "select" => Fact::Pick,
        "menu" | "option" => Fact::Opt,
        "checkbox" | "radio" | "filter" => Fact::Tick,
        "tab" => Fact::Tab,
        _ => return None,
    })
}

/// Words on buttons that finish something or lead on
fn leads_on(word: &str) -> bool {
    #[rustfmt::skip]
    let all = ["search", "apply", "submit", "done", "continue", "next", "update", "ok", "find", "send", "confirm", "save", "book", "reserve",
        "checkout", "buy", "go", "view", "result", "add", "select", "start", "show"];
    all.contains(&word)
}

/// What a thing is called on the page
fn label(n: &Node) -> &str {
    match n.k {
        Kind::Text => &n.t,
        _ => [&n.n, &n.guess, &n.ph].into_iter().find(|s| !s.is_empty()).map_or("", |s| s),
    }
}

fn unique(mut list: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    list.retain(|w| seen.insert(w.clone()));
    list
}

fn share(list: &[String], n: usize) -> &[String] {
    &list[..list.len().min(n)]
}

/// How much a word says: one that stands on every second button little, a rare one a lot.
struct Weights {
    on: HashMap<String, f64>,
    all: f64,
}

impl Weights {
    fn new(names: &[Vec<String>]) -> Self {
        let mut on = HashMap::new();
        for w in names.iter().flat_map(|l| l.iter().collect::<HashSet<_>>()) {
            *on.entry(w.clone()).or_insert(0.0) += 1.0;
        }
        Weights { on, all: names.len().max(1) as f64 }
    }

    fn of(&self, word: &str) -> f64 {
        let digits = word.bytes().all(|b| b.is_ascii_digit());
        (1.0 + self.all / self.on.get(word).unwrap_or(&0.7)).ln() * if digits { 0.8 } else { 1.0 }
    }
}

/// A bag of words that can say how well another text is covered by it.
struct Bag {
    list: Vec<String>,
    means: HashSet<&'static str>,
    seen: RefCell<HashMap<String, f64>>,
}

impl Bag {
    fn new(words: Vec<String>) -> Self {
        let list = unique(words);
        let means = list.iter().flat_map(|w| groups(w)).copied().collect();
        Bag { list, means, seen: RefCell::default() }
    }

    /// 0 to 1: is the word in this bag, or one that means the same?
    fn has(&self, word: &str) -> f64 {
        if let Some(s) = self.seen.borrow().get(word) {
            return *s;
        }
        let mut s = f64::from(self.list.iter().any(|w| w == word));
        if s == 0.0 {
            for c in self.list.iter().map(|w| close(word, w)) {
                if c > s {
                    s = c * 0.9;
                }
            }
        }
        if s < 0.6 && groups(word).iter().any(|g| self.means.contains(g)) {
            s = 0.6;
        }
        self.seen.borrow_mut().insert(word.to_string(), s);
        s
    }

    /// The share of another text that this bag explains, rare words counting more
    fn covers<'a>(&self, words: impl IntoIterator<Item = &'a String>, weights: &Weights) -> f64 {
        let (mut sum, mut all) = (0.0, 0.0);
        for w in words {
            let k = weights.of(w);
            all += k;
            sum += k * self.has(w);
        }
        if all == 0.0 { 0.0 } else { sum / all }
    }
}

type Around = (Option<usize>, Option<usize>, Option<usize>);

/// What all things on a page are compared with
struct View<'a> {
    o: &'a Outline<'a>,
    ask: &'a Ask<'a>,
    /// every control, and every text and heading with a number
    picks: Vec<usize>,
    /// their names in key words
    names: Vec<Vec<String>>,
    weights: Weights,
    goal: Bag,
    look: Bag,
    /// the words of the goal with a space around each
    goal_text: String,
    /// the kinds of things that the AI wants to see
    wanted: Vec<Fact>,
    /// how many have this role and name
    same: HashMap<(&'a str, &'a str), f64>,
    /// how many stand in this part of the page
    crowd: HashMap<Option<usize>, f64>,
    any_top: bool,
    /// the place in `picks` of what was used last
    last: Option<usize>,
    last_was_field: bool,
    /// what was typed last
    typed: Option<Bag>,
    used: HashSet<(&'a str, &'a str)>,
    /// what was not there before, if this is still the same page
    fresh: HashSet<usize>,
    /// how well the surroundings fit to the goal and to `look`
    around: RefCell<HashMap<Around, (f64, f64)>>,
}

/// The facts about every control, text and heading of a page.
pub fn facts(o: &Outline, ask: &Ask) -> Vec<Row> {
    let view = View::new(o, ask);
    (0..view.picks.len()).map(|j| view.row(j)).collect()
}

impl<'a> View<'a> {
    fn new(o: &'a Outline<'a>, ask: &'a Ask<'a>) -> Self {
        let nodes = o.nodes;
        let numbered = |n: &Node| n.k == Kind::Control || (n.i > 0 && n.k != Kind::Box);
        let picks: Vec<usize> = (0..nodes.len()).filter(|at| numbered(&nodes[*at])).collect();
        let names: Vec<_> = picks.iter().map(|at| keys(label(&nodes[*at]))).collect();
        let (mut same, mut crowd) = (HashMap::new(), HashMap::new());
        for at in &picks {
            *same.entry((nodes[*at].r.as_str(), label(&nodes[*at]))).or_insert(0.0) += 1.0;
            *crowd.entry(o.info[*at].region).or_insert(0.0) += 1.0;
        }
        let last = ask.history.last();
        View {
            weights: Weights::new(&names),
            goal: Bag::new(keys(ask.goal)),
            look: Bag::new(keys(ask.look)),
            goal_text: spaced(ask.goal),
            wanted: words(ask.look).iter().filter_map(|w| meant(w)).collect(),
            any_top: picks.iter().any(|at| o.info[*at].top),
            last: last.and_then(|last| find(nodes, &picks, last)),
            last_was_field: last
                .is_some_and(|l| matches!(l.kind, Some(Verb::Type | Verb::Select)) || is_field(&l.role) || is_pick(&l.role)),
            typed: last.filter(|l| !l.value.is_empty()).map(|l| Bag::new(keys(&l.value))),
            used: ask.history.iter().map(|h| (h.role.as_str(), h.name.as_str())).filter(|h| *h != ("", "")).collect(),
            fresh: fresh(nodes, &picks, ask.before),
            around: RefCell::default(),
            o,
            ask,
            picks,
            names,
            same,
            crowd,
        }
    }

    fn row(&self, j: usize) -> Row {
        let at = self.picks[j];
        let mut f = [0.0; FACTS];
        let kind = kind(&self.o.nodes[at]);
        f[kind as usize] = 1.0;
        let numbers = [self.wording(j), self.place(j), self.history(j, kind)];
        for (fact, x) in numbers.into_iter().flatten() {
            f[fact as usize] = x;
        }
        for (fact, is) in self.state(j, kind) {
            f[fact as usize] = f64::from(is);
        }
        let menu = f[Fact::Nav as usize] + f[Fact::Banner as usize] > 0.0;
        f[Fact::MenuCrowd as usize] = if menu { f[Fact::Crowd as usize] } else { 0.0 };
        Row { at, f }
    }

    /// How well do the words fit to what is wanted?
    fn wording(&self, j: usize) -> Vec<(Fact, f64)> {
        let n = &self.o.nodes[self.picks[j]];
        let (name, weights) = (&self.names[j], &self.weights);
        let text = label(n);
        let extra = if n.ph.is_empty() && n.d.is_empty() { vec![] } else { keys(&format!("{} {}", n.ph, n.d)) };
        let all = || name.iter().chain(&extra).take(14);
        let bag = Bag::new(if n.ph.is_empty() { name.clone() } else { keys(&format!("{text} {}", n.ph)) });
        let plain = spaced(text);
        let mut hints = keys(&n.x);
        hints.retain(|w| js::len(w) > 2);
        hints.truncate(12);
        hints.extend(code_keys(path(&n.u)).into_iter().take(12));
        let option = |x: &String| Some(keys(x)).filter(|l| !l.is_empty() && l.len() < 5).map_or(0.0, |l| self.goal.covers(&l, weights));
        let around = self.around(self.picks[j]);
        let mut out = vec![
            (Fact::NameInGoal, self.goal.covers(all(), weights)),
            (Fact::GoalInName, bag.covers(&self.goal.list, weights).sqrt()),
            (Fact::Phrase, f64::from(name.len() >= 2 && js::len(&plain) > 6 && self.goal_text.contains(&plain))),
            (Fact::AroundInGoal, around.0.sqrt()),
            (Fact::HintInGoal, self.goal.covers(&hints, weights)),
            (Fact::OptionInGoal, n.o.iter().map(option).fold(0.0, f64::max)),
            (Fact::ValueInGoal, self.goal.covers(share(&keys(&n.v), 8), weights)),
        ];
        if !self.look.list.is_empty() {
            out.extend([
                (Fact::NameInLook, self.look.covers(all(), weights)),
                (Fact::LookInName, bag.covers(&self.look.list, weights)),
                (Fact::AroundInLook, around.1),
                (Fact::HintInLook, self.look.covers(&hints, weights)),
            ]);
        }
        if let Some(typed) = &self.typed {
            out.push((Fact::Typed, (typed.covers(share(name, 6), weights) * 0.7).max(bag.covers(&typed.list, weights))));
        }
        out
    }

    /// How well do the row, the heading and the part of the page fit to the goal and to `look`?
    fn around(&self, at: usize) -> (f64, f64) {
        let Info { item, inside, section, region, .. } = self.o.info[at];
        let nodes = self.o.nodes;
        let key = (item.or(inside), section, region);
        if let Some(known) = self.around.borrow().get(&key) {
            return *known;
        }
        let near = key.0.map_or(String::new(), |b| match nodes[b].k {
            Kind::Control => label(&nodes[b]).to_string(),
            _ => text_below(self.o, b, 240),
        });
        let name = |at: Option<usize>| at.map_or("", |at| nodes[at].n.as_str());
        let near = keys(&format!("{near} {} {}", name(section), name(region)));
        let bag = Bag::new(keys(&near.join(" ")));
        let fits = (bag.covers(&self.goal.list, &self.weights), bag.covers(&self.look.list, &self.weights));
        self.around.borrow_mut().insert(key, fits);
        fits
    }

    /// Where does it stand, and among how many?
    fn place(&self, j: usize) -> Vec<(Fact, f64)> {
        let at = self.picks[j];
        let n = &self.o.nodes[at];
        let y = f64::from(n.b.map_or(n.y.unwrap_or(0), |b| b[1]));
        let count = |x: Option<&f64>| *x.unwrap_or(&1.0);
        vec![
            (Fact::Order, (j as f64).ln_1p() / (self.picks.len() as f64).ln_1p()),
            (Fact::FirstScreen, f64::from(y < 800.0)),
            (Fact::FarDown, ((y - 800.0).max(0.0) / 4000.0).min(1.0)),
            (Fact::Long, (self.names[j].len().saturating_sub(8) as f64 / 20.0).min(1.0)),
            (Fact::Twins, count(self.same.get(&(n.r.as_str(), label(n)))).ln() / 3.0),
            (Fact::Crowd, (count(self.crowd.get(&self.o.info[at].region)) / 20.0).ln().max(0.0) / 4.0),
        ]
    }

    /// How does it stand to what was used last?
    fn history(&self, j: usize, kind: Fact) -> Vec<(Fact, f64)> {
        let Some(last) = self.last.filter(|last| *last != j) else { return vec![] };
        let region = self.o.info[self.picks[j]].region;
        let same = region == self.o.info[self.picks[last]].region && region.is_some_and(|r| self.o.nodes[r].r != "main");
        let d = j as f64 - last as f64;
        vec![
            (Fact::NearLast, (-d.abs() / 6.0).exp()),
            (Fact::AfterLast, if d > 0.0 && d < 25.0 { 1.0 - d / 25.0 } else { 0.0 }),
            (Fact::SameBox, f64::from(same)),
            (Fact::NextField, f64::from(d > 0.0 && d <= 4.0 && matches!(kind, Fact::Field | Fact::Pick))),
        ]
    }

    /// Everything that is just true or false
    fn state(&self, j: usize, kind: Fact) -> [(Fact, bool); 28] {
        let at = self.picks[j];
        let (n, me, name) = (&self.o.nodes[at], &self.o.info[at], &self.names[j]);
        let text = label(n);
        let region = me.region.map_or("", |r| self.o.nodes[r].r.as_str());
        let go = matches!(kind, Fact::Button | Fact::Link | Fact::Clickable) && name.len() <= 4 && name.iter().any(|w| leads_on(w));
        let fresh = self.fresh.contains(&at);
        let called = if n.n.is_empty() { &n.guess } else { &n.n };
        let digits = js::trim(text);
        [
            (Fact::LookRole, !self.look.list.is_empty() && self.wanted.contains(&kind)),
            (Fact::OnTop, me.top),
            (Fact::BehindTop, self.any_top && !me.top),
            (Fact::Form, region == "form"),
            (Fact::Search, region == "search" || n.r == "searchbox"),
            (Fact::Main, region == "main" || region == "region"),
            (Fact::Nav, region == "navigation"),
            (Fact::Banner, region == "banner"),
            (Fact::Aside, region == "complementary"),
            (Fact::Footer, region == "contentinfo"),
            (Fact::Short, (1..=3).contains(&name.len())),
            (Fact::NoName, n.k == Kind::Control && n.n.is_empty()),
            (Fact::Disabled, n.is("disabled")),
            (Fact::Hover, n.hov > 0),
            (Fact::Filled, !n.v.is_empty() && kind == Fact::Field),
            (Fact::Done, ["checked", "selected", "current", "on"].iter().any(|s| n.is(s))),
            (Fact::Go, go),
            (Fact::GoAfterField, go && self.last_was_field),
            (Fact::Used, self.used.contains(&(n.r.as_str(), text))),
            (Fact::Fresh, fresh),
            (Fact::FreshOpt, fresh && (kind == Fact::Opt || me.item.is_some())),
            (Fact::FreshAfterField, fresh && self.last_was_field),
            (Fact::InItem, me.item.is_some()),
            (Fact::Nested, me.inside.is_some()),
            (Fact::Home, n.u == "/" || text.eq_ignore_ascii_case("home") || text.eq_ignore_ascii_case("logo")),
            (Fact::Number, (1..=4).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())),
            (Fact::EmptyField, n.v.is_empty() && kind == Fact::Field),
            // Was this one useful here before, for any task?
            (Fact::Known, self.ask.known.is_some_and(|k| k.contains(&format!("{}|{called}", n.r)))),
        ]
    }
}

/// The words of a text with a space around each
fn spaced(text: &str) -> String {
    format!(" {} ", words(text).join(" "))
}

/// An address without the website
fn path(url: &str) -> &str {
    let Some(rest) = url.strip_prefix("https://").or(url.strip_prefix("http://")) else { return url };
    match rest.find('/').unwrap_or(rest.len()) {
        0 => url,
        end => &rest[end..],
    }
}

/// Where in `picks` is the thing that was used last? By its number, else by role and name.
fn find(nodes: &[Node], picks: &[usize], last: &Past) -> Option<usize> {
    let number = picks.iter().position(|at| last.i > 0 && nodes[*at].i == last.i);
    number.or_else(|| picks.iter().position(|at| !last.name.is_empty() && nodes[*at].r == last.role && label(&nodes[*at]) == last.name))
}

/// What is new since the last look. If nearly everything is new, it is simply another page.
fn fresh(nodes: &[Node], picks: &[usize], before: Option<&HashSet<String>>) -> HashSet<usize> {
    let Some(before) = before.filter(|b| !b.is_empty()) else { return HashSet::new() };
    let new: HashSet<usize> = picks.iter().copied().filter(|at| !before.contains(&sign(&nodes[*at]))).collect();
    if (new.len() as f64) < picks.len() as f64 * 0.6 { new } else { HashSet::new() }
}

/// How a control is recognised again after the page has changed.
pub fn sign(n: &Node) -> String {
    let kind = match n.k {
        Kind::Control => &n.r,
        Kind::Text => "text",
        Kind::Heading => "heading",
        Kind::Box => "box",
    };
    let states: Vec<_> = n.s.iter().map(String::as_str).filter(|s| *s != "focused").collect();
    format!("{kind}|{}|{}|{}", label(n), n.v, states.join(","))
}

/// The signs of everything on a page that has a number.
pub fn signs(snap: &Snap) -> HashSet<String> {
    snap.nodes.iter().filter(|n| n.i > 0).map(sign).collect()
}

/// Turns facts into chances that add up to 1.
pub fn chances(rows: &[Row], model: &Model) -> Vec<f64> {
    let score = |row: &Row| row.f.iter().zip(&model.w).filter(|(x, _)| **x != 0.0).fold(0.0, |sum, (x, w)| sum + w * x);
    let scores: Vec<f64> = rows.iter().map(score).collect();
    let top = scores.iter().copied().fold(-1e9, f64::max);
    let parts: Vec<f64> = scores.iter().map(|x| (x - top).exp()).collect();
    let all: f64 = parts.iter().fold(0.0, |a, b| a + b);
    parts.iter().map(|x| x / if all == 0.0 { 1.0 } else { all }).collect()
}
