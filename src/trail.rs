//! Trails: what worked is remembered, so the second time costs next to nothing.
//!
//! A finished task becomes a route: a list of steps, each with a description of its control
//! that survives small changes of the page. The parts of the task that can vary ("Lisbon",
//! "2 people") become inputs, so the same route serves other cities and other numbers.
//!
//! A step is only repeated without asking if the task or the website itself explains it.
//! "Add to cart" next to the product that was asked for: yes. The cheapest offer of that
//! day: no, the AI has to look again.

use crate::dates::DATE_FORMS;
use crate::js::{self, cut, spaced};
use crate::outline::{outline, text_below};
use crate::place::{self, Spot};
use crate::words::{close, code_keys, keys, related};
use crate::{Cmd, Kind, Node, Result, Snap, Verb, guard};
use futures_util::future::BoxFuture;
use indexmap::IndexMap;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use url::{Url, form_urlencoded};

/// The values of a task, such as city = Lisbon, in the order in which they were found
pub type Inputs = IndexMap<String, String>;

fn none(s: &str) -> bool {
    s.is_empty()
}
fn no(b: &bool) -> bool {
    !*b
}
fn zero(n: &u32) -> bool {
    *n == 0
}
/// 0 and not 0.0, as version 1 wrote it
fn plain<S: serde::Serializer>(x: &f64, s: S) -> Result<S::Ok, S::Error> {
    if x.fract() == 0.0 && x.abs() < 1e15 { s.serialize_i64(*x as i64) } else { s.serialize_f64(*x) }
}

/// The description of a control that survives small changes of the page. `js/inpage.js` makes it (`fingerprint`),
/// the hands add `kind` and `text`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Print {
    pub role: String,
    pub name: String,
    pub css: String,
    pub hints: String,
    /// the text of the row it stands in
    pub row: String,
    /// the heading above
    pub section: String,
    pub kind: Kind,
    /// for a plain text that was clicked
    #[serde(skip_serializing_if = "none")]
    pub text: String,
}

/// One thing that was done, written down for the machine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Act {
    pub cmd: Cmd,
    pub ok: bool,
    /// it arrived, but nothing changed
    #[serde(default)]
    pub idle: bool,
    #[serde(default)]
    pub moved: bool,
    #[serde(default)]
    pub print: Option<Print>,
    /// where something was dragged to
    #[serde(default)]
    pub to: Option<Print>,
    /// where it was done, and where that led
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub led: String,
    #[serde(default)]
    pub status: Option<u16>,
    /// what stood in the field before something was typed into it
    #[serde(default)]
    pub had: Option<String>,
    #[serde(default)]
    pub node: Option<Node>,
    /// it lay on top of everything else
    #[serde(default)]
    pub top: bool,
    /// what was chosen freely from what the page showed
    #[serde(default)]
    pub choice: String,
    /// "on" or "off" for something that can be ticked
    #[serde(default)]
    pub state: String,
    /// somebody had to wait before it
    #[serde(default)]
    pub slow: bool,
}

impl Act {
    pub fn new(cmd: Cmd) -> Self {
        Act {
            cmd,
            ok: true,
            idle: false,
            moved: false,
            print: None,
            to: None,
            url: String::new(),
            led: String::new(),
            status: None,
            had: None,
            node: None,
            top: false,
            choice: String::new(),
            state: String::new(),
            slow: false,
        }
    }
}

/// One step of a route
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub verb: Verb,
    /// what is typed, chosen or opened, with {names} in place of the values
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "no")]
    pub enter: bool,
    /// "on" or "off": how a box shall be ticked afterwards
    #[serde(default, skip_serializing_if = "none")]
    pub state: String,
    /// the page took its time here
    #[serde(default, skip_serializing_if = "no")]
    pub slow: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub print: Option<Print>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Print>,
    /// only if it is there, such as a cookie banner
    #[serde(default, skip_serializing_if = "no")]
    pub maybe: bool,
    /// it led to an error page the first time, too
    #[serde(default, skip_serializing_if = "no")]
    pub err: bool,
    /// inputs that are only partly in this step. With another value somebody has to think again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub part: Vec<String>,
    /// a free choice, which the AI has to make every time
    #[serde(default, skip_serializing_if = "no")]
    pub choose: bool,
}

/// Where a route ended
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct End {
    pub path: String,
    pub title: String,
}

/// What the first time has cost
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct First {
    pub calls: u32,
    #[serde(serialize_with = "plain")]
    pub cost: f64,
}

/// A way through a website
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Route {
    /// the task with {names} in place of its values
    pub goal: String,
    pub inputs: Inputs,
    /// values that no step shows. They must be the same as the first time.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fixed: Vec<String>,
    pub start: String,
    /// did the person want to be told something?
    pub answers: bool,
    /// where the answer stood
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<Spot>,
    pub end: End,
    pub learned: String,
    pub uses: u32,
    pub first: First,
    pub steps: Vec<Step>,
    /// the same task in other words
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<String>,
    /// how often it led nowhere
    #[serde(skip_serializing_if = "zero")]
    pub fails: u32,
    /// by which the memory knows it again, as long as the program runs
    #[serde(skip)]
    pub id: u64,
}

/// Everything that is known about one website
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Site {
    pub host: String,
    /// how often a control was useful, whatever the task was
    pub used: IndexMap<String, u32>,
    pub routes: Vec<Route>,
    /// tasks that were forgotten here. They must not come back from the file.
    #[serde(skip)]
    gone: HashSet<String>,
    /// routes of the file that this version cannot read. They stay in it as they are.
    #[serde(skip)]
    odd: Vec<Value>,
}

/// A route that fits a task, with the values of today
#[derive(Clone, Debug, Default)]
pub struct Hit {
    pub route: Route,
    pub inputs: Inputs,
    /// false if a value differs that no step shows
    pub safe: bool,
}

/// What `Trails::recall` found out
#[derive(Clone, Debug)]
pub enum Recall {
    Hit(Hit),
    /// a similar task, which is not the same
    Near(Route),
    Nothing,
}

/// A small question for an AI, with the form of its answer
#[derive(Clone, Debug)]
pub struct Small {
    pub system: &'static str,
    pub schema: Value,
    pub text: String,
}

/// Asks an AI a small question and brings back its JSON.
pub type AskSmall<'a> = &'a (dyn Fn(Small) -> BoxFuture<'a, Result<Value>> + Send + Sync);

/// One changeable part of a task
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Var {
    pub name: String,
    pub value: String,
}

/// What an AI says about a finished task: which parts can change, and does somebody want to be told something?
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Vars {
    pub inputs: Vec<Var>,
    pub answer: bool,
    /// the core of the answer
    pub short: String,
}

/// A finished run, to be turned into a route
#[derive(Clone, Default)]
pub struct Run<'a> {
    pub goal: &'a str,
    pub start: &'a str,
    pub acts: &'a [Act],
    /// the address and the title of the last page, and the page itself
    pub url: &'a str,
    pub title: &'a str,
    pub snap: Option<&'a Snap>,
    pub answers: bool,
    pub answer: &'a str,
    pub data: Option<&'a Value>,
    pub tag: &'a str,
    /// where the answer stood before
    pub old: Option<&'a Spot>,
    pub vars: &'a [Var],
    pub cost: f64,
    pub calls: u32,
}

/// The memory of all websites. A cheap handle: many agents can share one.
#[derive(Clone)]
pub struct Trails(Arc<Shelf>);

struct Shelf {
    dir: PathBuf,
    sites: Mutex<HashMap<String, Site>>,
}

impl Default for Trails {
    fn default() -> Self {
        Trails::new(&home())
    }
}

/// The folder of the memory: PACENOTE_HOME, or ~/.pacenote.
pub fn home() -> PathBuf {
    match std::env::var_os("PACENOTE_HOME").filter(|x| !x.is_empty()) {
        Some(dir) => dir.into(),
        None => std::env::home_dir().unwrap_or_default().join(".pacenote"),
    }
}

// ------------------------------------------------------------------ texts

fn flat(s: &str) -> String {
    spaced(&s.to_lowercase())
}

fn bare(s: &str) -> String {
    flat(s).replace(['.', ',', ';', ':', '!', '?', '(', ')', '"', '\'', '“', '”', '‘', '’'], "")
}

/// Names often carry a number that changes, such as "Cart (3)".
fn still(s: &str) -> String {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| js::re(r"\d+([.,]\d+)*", ""));
    NUMBER.replace_all(&flat(s), "#").into_owned()
}

fn is_number(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

pub(crate) fn unique(list: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    list.into_iter().filter(|x| seen.insert(x.clone())).collect()
}

/// Is it a letter or a digit, of any language?
pub(crate) fn is_wordy(c: char) -> bool {
    static WORDY: LazyLock<Regex> = LazyLock::new(|| js::re(r"^[\p{L}\p{N}]$", "u"));
    if c.is_ascii() { c.is_ascii_alphanumeric() } else { WORDY.is_match(c.encode_utf8(&mut [0; 4])) }
}

/// `v.replace(/\s+/g, with)`
fn joined(v: &str, with: &str) -> String {
    static SPACES: LazyLock<Regex> = LazyLock::new(|| js::re(r"\s+", ""));
    SPACES.replace_all(v, with).into_owned()
}

type Form = (&'static str, fn(&str) -> String);

/// How a value looks inside an address: green tea, green%20tea, green+tea, green-tea, Green_tea.
const FORMS: [Form; 5] = [
    ("url", js::encode_part),
    ("plus", |v| js::encode_part(v).replace("%20", "+")),
    ("dash", |v| joined(v, "-")),
    ("low", |v| joined(&v.to_lowercase(), "-")),
    ("under", |v| joined(v, "_")),
];

fn forms() -> impl Iterator<Item = Form> {
    FORMS.into_iter().chain(DATE_FORMS)
}

/// Every {name} and {name:form} in a text. `{{name}}` is a secret and does not count.
fn slots_in(text: &str) -> impl Iterator<Item = (std::ops::Range<usize>, &str, &str)> {
    static SLOT: LazyLock<Regex> = LazyLock::new(|| js::re(r"\{(\w+?)(?::(\w+))?\}", ""));
    SLOT.captures_iter(text).filter_map(|c| {
        let all = c.get(0)?.range();
        let secret = text[..all.start].ends_with('{') || text[all.end..].starts_with('}');
        (!secret).then(|| (all, c.get(1).map_or("", |m| m.as_str()), c.get(2).map_or("", |m| m.as_str())))
    })
}

fn swap_slots(text: &str, with: impl Fn(&str, &str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for (at, name, form) in slots_in(text) {
        out.push_str(&text[done..at.start]);
        out.push_str(with(name, form).as_deref().unwrap_or(&text[at.clone()]));
        done = at.end;
    }
    out + &text[done..]
}

fn without_slots(text: &str) -> String {
    swap_slots(text, |_, _| Some(" ".into()))
}

/// Puts today's values into a remembered text. `{{name}}` is a secret and stays as it is.
pub fn fill_in(text: &str, inputs: &Inputs) -> String {
    swap_slots(text, |name, form| {
        let v = inputs.get(name)?;
        let made = forms().find(|(f, _)| *f == form).map(|(_, make)| make(v));
        Some(made.filter(|x| !x.is_empty()).unwrap_or_else(|| v.clone()))
    })
}

/// The names of the inputs in a remembered text.
pub fn slots(text: &str) -> Vec<String> {
    unique(slots_in(text).map(|(_, name, _)| name.to_string()).collect())
}

// ------------------------------------------------------------------ addresses

/// Under which name a website is remembered. Two apps on the same computer are two places.
pub fn place(url: &str) -> String {
    let host = guard::host(url);
    let port = if guard::is_private(&host) { Url::parse(url).ok().and_then(|u| u.port()) } else { None };
    port.map_or(host.clone(), |p| format!("{host}:{p}"))
}

/// The path of an address, without the numbers that change.
pub fn path_of(url: &str) -> String {
    static CHANGES: LazyLock<Regex> = LazyLock::new(|| js::re(r"\d{3,}|[0-9a-f-]{16,}", "i"));
    Url::parse(url).map_or(String::new(), |u| CHANGES.replace_all(u.path(), "#").into_owned())
}

/// What only tracks or counts visitors, what only turns pages, and what says nothing about a task.
static NOISE: LazyLock<Regex> =
    LazyLock::new(|| js::re(r"^(utm_\w*|gclid|fbclid|msclkid|_ga|ref|ref_\w*|sid|phpsessid|jsessionid|session\w*|csrf\w*|t|ts)$", "i"));
static PAGING: LazyLock<Regex> =
    LazyLock::new(|| js::re(r"^(page|p|limit|per_?page|size|rows|offset|start|sort|order|view|tab|v|version)$", "i"));
const PLAIN: [&str; 26] = [
    "index",
    "html",
    "htm",
    "php",
    "asp",
    "aspx",
    "jsp",
    "home",
    "main",
    "default",
    "start",
    "app",
    "search",
    "find",
    "result",
    "searchresult",
    "query",
    "login",
    "logon",
    "signin",
    "account",
    "user",
    "wiki",
    "page",
    "web",
    "site",
];

/// An address without its website, and without what only tracks visitors.
pub fn local(url: &str) -> String {
    let Ok(u) = Url::parse(url) else { return "/".into() };
    let mut query = u.query().unwrap_or_default().to_string();
    if u.query_pairs().any(|(k, _)| NOISE.is_match(&k)) {
        query = form_urlencoded::Serializer::new(String::new()).extend_pairs(u.query_pairs().filter(|(k, _)| !NOISE.is_match(k))).finish();
    }
    // Some apps keep the page they show behind the #.
    let hash = u.fragment().filter(|h| !h.strip_prefix('!').unwrap_or(h).strip_prefix('/').unwrap_or_default().is_empty());
    let mark = if query.is_empty() { "" } else { "?" };
    format!("{}{mark}{query}{}", u.path(), hash.map(|h| format!("#{h}")).unwrap_or_default())
}

/// Two ways to write the same address are the same after this.
pub fn level(path: &str) -> String {
    static INDEX: LazyLock<Regex> = LazyLock::new(|| js::re(r"index\.\w+$", ""));
    let t = js::decode_part(path).unwrap_or_else(|| path.to_string()).to_lowercase();
    let t = INDEX.replace(&t, "");
    t.strip_suffix('/').unwrap_or(&t).to_string()
}

/// Can this address be read out of the task? "/product/8842" cannot be read out of "What does it cost?".
/// It says something of its own, so the same words may mean another product next time.
pub fn explained(address: &str, goal: &str) -> bool {
    static NUMBERS: LazyLock<Regex> = LazyLock::new(|| js::re(r"\d+", ""));
    let text = without_slots(&address[site_end(address)..]);
    let (path, query) = text.split_once('?').unwrap_or((&text, ""));
    let mut said = path.to_string();
    for (k, v) in form_urlencoded::parse(query.strip_prefix('?').unwrap_or(query).as_bytes()) {
        if !PAGING.is_match(&k) && !matches!(&*v, "" | "0" | "1") {
            said.push(' ');
            said.push_str(&v);
        }
    }
    let said = js::decode_part(&said).unwrap_or(said);
    let known: HashSet<&str> = NUMBERS.find_iter(goal).map(|m| m.as_str()).collect();
    if NUMBERS.find_iter(&said).any(|d| !known.contains(d.as_str())) {
        return false;
    }
    let about = keys(goal);
    slots_in(address).next().is_some()
        || code_keys(&said).iter().all(|w| js::len(w) < 3 || PLAIN.contains(&w.as_str()) || about.iter().any(|x| close(w, x) > 0.8))
}

/// Where the website ends in an address: `https://shop.com/tea`, `shop.com/tea`
fn site_end(address: &str) -> usize {
    static SITE: LazyLock<Regex> = LazyLock::new(|| js::re(r"^(?:[a-z][a-z0-9+.-]*:\/\/[^/?#]*|[\w-]+(?:\.[\w-]+)+(?::\d+)?)", "i"));
    let end = SITE.find(address).map_or(0, |m| m.end());
    let more = address[end..].chars().next().is_some_and(|c| !"/?#".contains(c));
    if more { 0 } else { end }
}

/// Where does this way begin today: on the page that is open (`Some(true)`), at its own start (`Some(false)`), or nowhere,
/// because it once began on a page that the task alone does not lead to?
pub fn begins(route: &Route, inputs: &Inputs, here: &str, goal: &str) -> Option<bool> {
    if level(&fill_in(&route.start, inputs)) == level(here) || !explained(here, goal) {
        return Some(true);
    }
    explained(&route.start, goal).then_some(false)
}

/// Share of the words of `text` that the word list explains.
fn covered(text: &str, list: &[String]) -> f64 {
    let mine = unique(keys(text));
    if mine.is_empty() {
        return 1.0;
    }
    mine.iter().filter(|w| list.iter().any(|x| x == *w || close(w, x) > 0.8)).count() as f64 / mine.len() as f64
}

// ------------------------------------------------------------------ patterns

/// Words that change nothing about a task
const LITTLE: [&str; 8] = ["the", "an", "a", "please", "kindly", "just", "also", "then"];

/// A piece of a pattern such as "Add {item} to the cart"
enum Piece {
    /// exactly this, in big or small letters
    Text(Vec<char>),
    /// at least so many signs that are no letters and no digits
    Gap(usize),
    /// any number of little words
    Little,
    /// the value of an input, as short as possible
    Value(usize),
    /// the value of an input that stood there before
    Again(usize),
}

/// One letter for all ways to write it. The dotless i is a letter of its own.
fn fold(c: char) -> char {
    if c.is_ascii() || c == 'ı' {
        return c.to_ascii_lowercase();
    }
    let mut up = c.to_uppercase();
    let up = if up.len() == 1 { up.next().unwrap_or(c) } else { c };
    let mut low = up.to_lowercase();
    if low.len() == 1 { low.next().unwrap_or(up) } else { up }
}

fn folded(s: &str) -> Vec<char> {
    s.chars().map(fold).collect()
}

/// A part of a pattern, forgiving other commas and little words. Next to a value nothing is forgiven, or the value would change.
fn loosely(text: &str, first: bool, last: bool) -> Vec<Piece> {
    let words: Vec<&str> = text.split(|c| !is_wordy(c)).filter(|w| !w.is_empty()).collect();
    let little = |k: usize| LITTLE.contains(&words[k]) && (k > 0 || first) && (k + 1 < words.len() || last);
    let keep: Vec<&str> = (0..words.len()).filter(|k| !little(*k)).map(|k| words[k]).collect();
    if keep.is_empty() {
        return vec![Piece::Text(folded(text))];
    }
    let lead = &text[..text.find(is_wordy).unwrap_or(0)];
    let tail = &text[text.trim_end_matches(|c| !is_wordy(c)).len()..];
    let mut out = if first { vec![Piece::Gap(0), Piece::Little] } else { vec![Piece::Text(folded(lead))] };
    for (k, w) in keep.iter().enumerate() {
        if k > 0 {
            out.extend([Piece::Gap(1), Piece::Little]);
        }
        out.push(Piece::Text(folded(w)));
    }
    out.push(if last { Piece::Gap(0) } else { Piece::Text(folded(tail)) });
    out
}

/// Looks for the values in a text. The first way that fits counts, and every value is as short as possible.
struct Search<'a> {
    pieces: &'a [Piece],
    text: &'a [char],
    /// where each value stands
    found: Vec<(usize, usize)>,
    /// what was tried before and led nowhere
    dead: HashSet<(usize, usize)>,
}

impl Search<'_> {
    fn gap(&self, at: usize) -> usize {
        self.text[at..].iter().take_while(|c| !is_wordy(**c)).count()
    }

    /// Where a little word and the gap behind it end
    fn little(&self, at: usize) -> Option<usize> {
        LITTLE.iter().find_map(|w| {
            let end = at + w.len();
            let gap = if self.text[at..].iter().copied().take(w.len()).eq(w.chars()) { self.gap(end) } else { 0 };
            (gap > 0).then_some(end + gap)
        })
    }

    /// Does the rest of the text fit from the piece number `k` on?
    fn fits(&mut self, mut k: usize, mut at: usize) -> bool {
        while let Some(piece) = self.pieces.get(k) {
            k += 1;
            match piece {
                Piece::Text(t) if self.text[at..].starts_with(t) => at += t.len(),
                Piece::Gap(least) if self.gap(at) >= *least => at += self.gap(at),
                Piece::Little => {
                    // As many as there are. If that leads nowhere, one of them belongs to the pattern.
                    let ends: Vec<usize> = std::iter::successors(self.little(at), |e| self.little(*e)).collect();
                    if ends.into_iter().rev().any(|end| self.fits(k, end)) {
                        return true;
                    }
                }
                Piece::Value(n) => return self.value(*n, k, at),
                Piece::Again(n) => {
                    let (a, b) = self.found[*n];
                    if !self.text[at..].starts_with(&self.text[a..b]) {
                        return false;
                    }
                    at += b - a;
                }
                _ => return false,
            }
        }
        self.text[at..].iter().all(|c| ".!?".contains(*c))
    }

    fn value(&mut self, n: usize, k: usize, at: usize) -> bool {
        let alone = !self.pieces.iter().any(|p| matches!(p, Piece::Again(_)));
        if alone && !self.dead.insert((k, at)) {
            return false;
        }
        (at + 1..=self.text.len()).any(|end| {
            self.found[n] = (at, end);
            self.fits(k, end)
        })
    }
}

/// Does this task fit the pattern of a route? "Add {item} to the cart" fits "add tea to the cart", and "please add tea to cart".
/// `first` are the values of the first time.
pub fn fits(pattern: &str, goal: &str, first: &Inputs) -> Option<Inputs> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| js::re(r"\{(\w+)\}", ""));
    static JOIN: LazyLock<Regex> =
        LazyLock::new(|| js::re(r"\b(and|then|or|but|after|before|und|dann|oder|et|puis|ou|y|luego|e|poi)\b", "i"));
    let text: Vec<char> = spaced(goal).chars().collect();
    let low: Vec<char> = text.iter().copied().map(fold).collect();
    let pattern = flat(pattern);
    let pattern = pattern.trim_end_matches(['.', '!', '?']);
    let names: Vec<&str> = NAME.captures_iter(pattern).filter_map(|c| Some(c.get(1)?.as_str())).collect();
    let parts: Vec<&str> = NAME.split(pattern).collect();
    // "Search for {what}" must not swallow "tea and then buy the first one".
    let modest = |(k, v): (&String, &String)| {
        let was = first.get(k).map_or("", |x| x.as_str());
        (!JOIN.is_match(v) || JOIN.is_match(was)) && v.split(' ').count() <= 5.max(2 * was.split(' ').count() + 1)
    };
    for loose in [false, true] {
        let mut order: Vec<&str> = Vec::new();
        let mut pieces = Vec::new();
        for (k, part) in parts.iter().enumerate() {
            if loose && !part.is_empty() {
                pieces.extend(loosely(part, k == 0, k + 1 == parts.len()));
            } else {
                pieces.push(Piece::Text(folded(part)));
            }
            let Some(name) = names.get(k) else { continue };
            let at = order.iter().position(|n| n == name);
            pieces.push(at.map_or(Piece::Value(order.len()), Piece::Again));
            if at.is_none() {
                order.push(name);
            }
        }
        let mut search = Search { pieces: &pieces, text: &low, found: vec![(0, 0); order.len()], dead: HashSet::new() };
        if !search.fits(0, 0) {
            continue;
        }
        let value = |(a, b): (usize, usize)| js::trim(&text[a..b].iter().collect::<String>()).to_string();
        let inputs: Inputs = order.iter().map(|n| n.to_string()).zip(search.found.into_iter().map(value)).collect();
        if inputs.iter().all(modest) {
            return Some(inputs);
        }
    }
    None
}

/// Where a value stands in a text as a word of its own. What is already in {braces} does not count.
fn stands(text: &str, v: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find(v).map(|k| from + k) {
        let end = at + v.len();
        let before = text[..at].chars().next_back().is_some_and(|c| c == '{' || is_wordy(c));
        let after = text[end..].chars().next().is_some_and(|c| c == '}' || is_wordy(c));
        if !before && !after {
            out.push(at);
        }
        from = if before || after { at + text[at..].chars().next().map_or(1, char::len_utf8) } else { end };
    }
    out
}

/// Writes something else at all these places, where `len` bytes stand now.
fn put(text: &str, places: &[usize], len: usize, with: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for at in places {
        out.push_str(&text[done..*at]);
        out.push_str(with);
        done = at + len;
    }
    out + &text[done..]
}

/// The task with names in place of its values. A lone "2" that stands there twice could mean two things, so it stays.
fn pattern(goal: &str, mut values: Vec<(String, String)>) -> (String, Inputs) {
    let mut text = goal.to_string();
    let mut inputs = Inputs::new();
    values.sort_by_key(|(_, v)| std::cmp::Reverse(js::len(v)));
    for (k, v) in values {
        if k.is_empty() || v.is_empty() || inputs.contains_key(&k) {
            continue;
        }
        let at = stands(&text, &v);
        if at.is_empty() || (at.len() > 1 && (js::len(&v) < 3 || is_number(&v))) {
            continue;
        }
        text = put(&text, &at, v.len(), &format!("{{{k}}}"));
        inputs.insert(k, v);
    }
    (text, inputs)
}

/// Values that no step shows must be the same as the first time.
pub fn safe(route: &Route, inputs: &Inputs) -> bool {
    let value = |l: &Inputs, k: &str| flat(l.get(k).map_or("", |v| v.as_str()));
    route.fixed.iter().all(|k| value(inputs, k) == value(&route.inputs, k))
}

// ------------------------------------------------------------------ finding a control again

/// How well a name fits the one that is looked for
struct Wanted {
    name: String,
    still: String,
    keys: Vec<String>,
    /// how much two names must have in common from the beginning, if the value stands at the front
    head: usize,
}

impl Wanted {
    fn new(said: &str, inputs: &Inputs) -> Self {
        let name = bare(&fill_in(said, inputs));
        // "flask 2026-02-19 A simple framework" is the one for flask, although for requests the rest was different:
        // up to there, and a bit further, both read the same.
        let front = &said[..said.find('}').map_or(0, |k| k + 1)];
        let head = if slots(said).is_empty() { usize::MAX } else { js::len(&still(&bare(&fill_in(front, inputs)))) + 5 };
        Wanted { still: still(&name), keys: keys(&name), name, head }
    }

    fn score(&self, name: &str) -> f64 {
        if self.name.is_empty() {
            return if name.is_empty() { 0.0 } else { -2.0 };
        }
        if name == self.name {
            return 5.0;
        }
        let name_still = still(name);
        if name_still == self.still && !is_number(&self.name) {
            return 4.5;
        }
        let begins = name.starts_with(&self.name) || self.name.starts_with(name);
        if !name.is_empty() && begins && js::len(name).min(js::len(&self.name)) > 3 {
            return 3.0;
        }
        if name_still.encode_utf16().zip(self.still.encode_utf16()).take_while(|(a, b)| a == b).count() > self.head {
            return 4.0;
        }
        let have: HashSet<String> = keys(name).into_iter().collect();
        let most = self.keys.len().max(have.len());
        let part = if self.keys.is_empty() { 0.0 } else { self.keys.iter().filter(|w| have.contains(*w)).count() as f64 / most as f64 };
        if part >= 0.6 { 3.0 * part } else { -3.0 }
    }
}

/// Finds the control of a remembered step on the page as it is today. `by_path` is the number of the element at the remembered place, 0 if there is none.
pub fn spot<'a>(print: &Print, snap: &'a Snap, inputs: &Inputs, by_path: u32) -> Option<&'a Node> {
    let o = outline(snap);
    let long = |text: &str| keys(text).into_iter().filter(|w| js::len(w) > 2).collect::<Vec<_>>();
    let wanted = Wanted::new(if print.name.is_empty() { &print.text } else { &print.name }, inputs);
    let hints: HashSet<String> = long(&print.hints).into_iter().collect();
    let section = still(&fill_in(&print.section, inputs));
    let row = Row::new(&print.row, inputs);
    let mut rows: HashMap<usize, bool> = HashMap::new();
    let mut best: Vec<(&Node, f64)> = Vec::new();
    for (n, info) in snap.nodes.iter().zip(&o.info) {
        if n.i == 0 || (print.kind == Kind::Control && n.k != Kind::Control) {
            continue;
        }
        let mut s = wanted.score(&bare(n.said()));
        if (!n.r.is_empty() && n.r == print.role) || (n.k == Kind::Text && print.kind == Kind::Text) {
            s += 2.0;
        }
        if !print.section.is_empty() && info.section.is_some_and(|at| still(&snap.nodes[at].n) == section) {
            s += 1.5;
        }
        if !hints.is_empty() && !n.x.is_empty() {
            let mine = long(&n.x);
            let both = mine.iter().filter(|w| hints.contains(*w)).count();
            let all = mine.iter().collect::<HashSet<_>>().len().max(hints.len());
            s += 2.0 * (both as f64 / all as f64);
        }
        // The right "Add" button among twenty: its row must be the row that is meant, wherever it stands today.
        let mut same_row = true;
        if let Some(item) = info.item.filter(|_| row.words.len() > 1) {
            same_row = *rows.entry(item).or_insert_with(|| row.is(&text_below(&o, item, 600)));
            s += if same_row { 3.0 } else { -6.0 };
        }
        if n.i == by_path && same_row {
            s += 2.0;
        }
        if s >= 5.0 {
            best.push((n, s));
        }
    }
    best.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (n, s) = *best.first().filter(|b| b.1 >= 6.5)?;
    // Two equally good candidates mean we do not know.
    let unsure = best.get(1).is_some_and(|b| s - b.1 < 0.4 && b.0.i != n.i);
    (!unsure).then_some(n)
}

/// The row that is looked for
struct Row {
    words: Vec<String>,
    /// today's values, which must stand in it
    values: Vec<String>,
}

impl Row {
    fn new(row: &str, inputs: &Inputs) -> Self {
        let words = keys(&fill_in(row, inputs).split(|c: char| c.is_ascii_digit()).collect::<Vec<_>>().join(" "));
        let values = slots(row).iter().filter_map(|k| inputs.get(k)).map(|v| flat(v)).filter(|v| !v.is_empty()).collect();
        Row { words, values }
    }

    fn is(&self, text: &str) -> bool {
        let text = flat(text);
        if !self.values.is_empty() {
            return self.values.iter().all(|v| text.contains(v.as_str()));
        }
        let have: HashSet<String> = keys(&text).into_iter().collect();
        self.words.iter().filter(|w| have.contains(*w)).count() as f64 / self.words.len() as f64 >= 0.6
    }
}

// ------------------------------------------------------------------ what mattered in a run

/// Steps that only look around: addresses, links, and a search whose words end up in the address.
fn looks(a: &Act) -> bool {
    // Links that do something instead of leading somewhere.
    static DOES: LazyLock<Regex> = LazyLock::new(|| {
        js::re(
            r"\b(add|buy|book|order|sign|log|join|subscribe|apply|select|choose|set|switch|change|use|save|remove|delete|send|submit|confirm|start|stop|follow|vote|like)\b",
            "i",
        )
    });
    match a.cmd.verb {
        Verb::Open => true,
        Verb::Click => a.moved && a.print.as_ref().is_some_and(|p| p.role == "link" && !DOES.is_match(&p.name)),
        Verb::Type => {
            let value = flat(a.cmd.value.as_deref().unwrap_or_default());
            a.moved && a.cmd.enter && Url::parse(&a.led).is_ok_and(|u| u.query_pairs().any(|(_, v)| flat(&v) == value))
        }
        _ => false,
    }
}

/// Is it the same field?
fn same_field(a: &Act, b: &Act) -> bool {
    let css = |x: &Act| x.print.as_ref().map(|p| p.css.clone()).filter(|c| !c.is_empty());
    css(a).is_some() && css(a) == css(b)
}

/// Keeps only the steps that mattered: no failures, no dead ends, no corrections, no detours.
/// `asks`: was the task only to find something out?
pub fn essence(acts: &[Act], asks: bool) -> Vec<Act> {
    use Verb::*;
    let mut out: Vec<Act> = Vec::new();
    let mut slow = false;
    for a in acts {
        slow |= a.ok && a.cmd.verb == Wait;
        if !a.ok || a.idle || matches!(a.cmd.verb, Find | Read | Wait | Note | Scroll | Hover | Reload | Forward) {
            continue;
        }
        if a.cmd.verb == Back {
            while out.pop().is_some_and(|x| !x.moved) {}
            continue;
        }
        // Clicking into a field first and typing then is one step, not two.
        let into = |x: &Act| x.cmd.verb == Click && !x.moved && same_field(x, a) && a.print.as_ref().is_some_and(|p| p.role != "clickable");
        if a.cmd.verb == Type && out.last().is_some_and(into) {
            slow |= out.pop().is_some_and(|x| x.slow);
        }
        // Typed again into the same field: a correction, unless the page had taken the first text and emptied the field.
        if matches!(a.cmd.verb, Type | Select) && a.had.as_deref() != Some("") {
            let before = out.iter().rposition(|x| x.cmd.verb == a.cmd.verb && same_field(x, a) && x.url == a.url);
            if let Some(at) = before.filter(|at| !out[at + 1..].iter().any(|x| x.moved)) {
                slow |= out.remove(at).slow;
            }
        }
        out.push(Act { slow: slow || a.slow, ..a.clone() });
        slow = false;
    }
    without_detours(out, asks)
}

/// Who opens an address by hand needs none of the steps before it, if they led to another website, to an error, or were only a look around.
fn without_detours(mut out: Vec<Act>, asks: bool) -> Vec<Act> {
    let looking = asks && out.iter().all(looks);
    let mut i = out.len();
    while i > 1 {
        i -= 1;
        if out[i].cmd.verb != Verb::Open {
            continue;
        }
        let here = place(&out[i].led);
        while i > 0 && out[i - 1].moved && (looking || out[i - 1].status >= Some(400) || place(&out[i - 1].led) != here) {
            i -= 1;
            out.remove(i);
        }
    }
    out
}

// ------------------------------------------------------------------ learning a route

/// The inputs of a finished task, and every way they can turn up in it
struct Swap {
    all: Vec<Known>,
}

struct Known {
    name: String,
    value: String,
    /// finds the value, also with other commas: "June 14 2027" is also "June 14, 2027"
    loose: Option<fancy_regex::Regex>,
    dates: Vec<(&'static str, String)>,
}

impl Known {
    fn new((name, value): (&String, &String)) -> Self {
        static GAPS: LazyLock<Regex> = LazyLock::new(|| js::re(r"[\s,]+", ""));
        static SIGNS: LazyLock<Regex> = LazyLock::new(|| js::re(r"[.*+?^${}()|[\]\\]", ""));
        let words: Vec<String> = GAPS.split(value).map(|w| SIGNS.replace_all(w, r"\$0").into_owned()).collect();
        // Only a value of many thousand signs can make a pattern that is too large. Then it stays where it stands.
        let edge = r"[0-9A-Za-z\p{L}\p{N}";
        let loose = fancy_regex::Regex::new(&format!(
            r"(?i)(?<!{edge}{{]){}(?!{edge}}}])",
            words.join(r"[\t-\r \x{a0}\x{1680}\x{2000}-\x{200a}\x{2028}\x{2029}\x{202f}\x{205f}\x{3000}\x{feff},]+")
        ));
        let dates = DATE_FORMS.iter().map(|(f, make)| (*f, make(value))).filter(|(_, x)| !x.is_empty()).collect();
        Known { name: name.clone(), value: value.clone(), loose: loose.ok(), dates }
    }

    fn slot(&self, form: &str) -> String {
        if form.is_empty() { format!("{{{}}}", self.name) } else { format!("{{{}:{form}}}", self.name) }
    }
}

impl Swap {
    /// Puts names in place of values.
    fn text(&self, text: &str) -> String {
        self.all.iter().fold(text.to_string(), |t, k| k.swap(t))
    }

    /// The same for the text of a row, where a short value or a number can stand by chance.
    fn row(&self, text: &str) -> String {
        let long = self.all.iter().filter(|k| js::len(&k.value) > 2 && !is_number(&k.value));
        long.fold(text.to_string(), |t, k| k.swap_words(t))
    }

    fn url(&self, text: &str) -> String {
        self.all.iter().fold(text.to_string(), |t, k| k.swap_url(t))
    }
}

impl Known {
    fn swap_words(&self, t: String) -> String {
        let swapped =
            self.loose.as_ref().and_then(|r| r.try_replacen(&t, 0, fancy_regex::NoExpand(&self.slot(""))).ok().map(|x| x.into_owned()));
        swapped.unwrap_or(t)
    }

    fn swap(&self, t: String) -> String {
        let t = self.swap_words(t);
        let form = self.dates.iter().find(|(_, x)| *x == t).map(|(f, _)| self.slot(f));
        form.unwrap_or(t)
    }

    fn swap_url(&self, mut t: String) -> String {
        // "facebook/react" stands in an address as it is, "green tea" does not.
        let v = &self.value;
        let as_it_is = (if js::encode_part(v) == *v { "url" } else { "" }, v.clone());
        let others = forms().map(|(f, make)| (f, make(v))).filter(|(_, x)| !x.is_empty() && x != v);
        for (form, x) in std::iter::once(as_it_is).chain(others) {
            let whole = stands(&t, &x);
            // "issue 4512" is the 4512 in the address, if there is only one.
            if js::len(&x) > 2 && (!is_number(&x) || whole.len() == 1) {
                t = put(&t, &whole, x.len(), &self.slot(form));
                continue;
            }
            // A lone 2 in an address could mean anything, unless exactly one part of the query is 2.
            let lone = parts_of_query(&t, &x);
            if lone.len() == 1 {
                t = put(&t, &lone, x.len(), &self.slot(form));
            }
        }
        t
    }
}

/// Where `x` is the whole value of a part of the query, as in "?page=2"
fn parts_of_query(t: &str, x: &str) -> Vec<usize> {
    let is_value = |at: &usize| {
        let after = t[at + x.len()..].chars().next();
        let Some(before) = t[..*at].strip_suffix('=').filter(|_| after.is_none_or(|c| c == '&' || c == '#')) else { return false };
        // The name of the part has at least one sign, and a ? or & in front of it.
        let from = before.rfind(['=', '&', '#']);
        let name = &before[from.map_or(0, |k| k + 1)..];
        let behind_and = from.is_some_and(|k| before[k..].starts_with('&')) && !name.is_empty();
        behind_and || name.split_once('?').is_some_and(|(_, k)| !k.is_empty())
    };
    t.match_indices(x).map(|(at, _)| at).filter(is_value).collect()
}

/// Things that only have to be done if they get in the way.
fn is_in_the_way(name: &str) -> bool {
    static AWAY: LazyLock<Regex> = LazyLock::new(|| {
        js::re(
            r"^(accept|agree|allow|reject|decline|refuse|close|dismiss|got it|ok|okay|no,? thanks|not now|maybe later|later|skip|continue without|x|×|✕|akzeptieren|ablehnen|schlie|accepter|refuser|fermer|aceptar|rechazar|cerrar|accetta|rifiuta|chiudi|aceitar)",
            "i",
        )
    });
    AWAY.is_match(js::trim(name))
}

/// A step of a route out of what was done. `about` are the words of the task.
fn step(a: &Act, swap: &Swap, about: &[String]) -> Step {
    let print = |p: &Print| Print { name: swap.text(&p.name), row: swap.row(&p.row), text: swap.text(&p.text), ..p.clone() };
    let value = a.cmd.value.as_deref();
    let mut s = Step {
        verb: a.cmd.verb,
        value: value.map(|v| if a.cmd.verb == Verb::Open { swap.url(v) } else { swap.text(v) }),
        enter: a.cmd.enter,
        state: a.state.clone(),
        slow: a.slow,
        print: a.print.as_ref().map(print),
        to: a.to.as_ref().map(|p| Print { text: p.text.clone(), ..print(p) }),
        maybe: a.top && a.print.as_ref().is_some_and(|p| is_in_the_way(name_of(p))),
        err: a.moved && a.status >= Some(400),
        part: Vec::new(),
        choose: false,
    };
    let used = s.slots();
    let shown = format!("{} {}", s.print.as_ref().map_or("", name_of), s.value.as_deref().unwrap_or_default());
    let words: HashSet<String> = keys(&without_slots(&shown)).into_iter().collect();
    // "14" is part of "June 14": with another date this step has to be thought about again.
    let partly = |v: &str| keys(v).iter().any(|w| (js::len(w) > 2 || is_number(w)) && words.contains(w));
    s.part = swap.all.iter().filter(|k| !used.contains(&k.name) && partly(&k.value)).map(|k| k.name.clone()).collect();
    let typed = value.filter(|v| matches!(a.cmd.verb, Verb::Type | Verb::Select) && !v.contains("{{"));
    let chosen = !a.choice.is_empty() && covered(&a.choice, about) < 0.6;
    s.choose = used.is_empty() && !s.maybe && (chosen || typed.is_some_and(|v| covered(v, about) < 0.6));
    s
}

fn name_of(p: &Print) -> &str {
    if p.name.is_empty() { &p.text } else { &p.name }
}

impl Step {
    /// The inputs that are in this step
    fn slots(&self) -> Vec<String> {
        let mut texts = vec![self.value.as_deref().unwrap_or_default()];
        texts.extend(self.print.iter().flat_map(|p| [p.name.as_str(), &p.text, &p.row]));
        texts.extend(self.to.iter().flat_map(|p| [p.name.as_str(), &p.row]));
        unique(texts.into_iter().flat_map(slots).collect())
    }
}

/// A name for an input that can stand in {braces}
fn input_name(name: &str) -> String {
    static OTHER: LazyLock<Regex> = LazyLock::new(|| js::re(r"\W+", ""));
    let name = OTHER.replace_all(name, "_").to_lowercase();
    if name.starts_with(|c: char| c.is_ascii_digit()) { format!("_{name}") } else { name }
}

/// Turns a finished run into a route, or into nothing if nothing was done.
fn route(run: &Run) -> Option<Route> {
    let acts = essence(run.acts, run.answers);
    // A question that the first page answers is a route without steps.
    if acts.is_empty() && !run.answers {
        return None;
    }
    // Only words that really stand in the task can be inputs. Longer ones first, so that "New York City" wins over "New York".
    let vars = run.vars.iter().map(|v| (input_name(&v.name), js::trim(&v.value).to_string())).collect();
    let (goal, inputs) = pattern(run.goal, vars);
    let swap = Swap { all: inputs.iter().map(Known::new).collect() };
    let about = keys(run.goal);
    let start = swap.url(run.start);
    let steps: Vec<Step> = acts.iter().map(|a| step(a, &swap, &about)).collect();
    let asked = place::Asked { goal: run.goal, inputs: Some(&inputs), data: run.data, tag: run.tag, old: run.old };
    let at = run.snap.filter(|_| run.answers && !run.answer.is_empty()).and_then(|snap| place::remember(snap, run.answer, asked));
    let mut seen: HashSet<String> = slots(&start).into_iter().collect();
    seen.extend(steps.iter().flat_map(|s| s.slots().into_iter().chain(s.part.clone())));
    let fixed = inputs.keys().filter(|k| !seen.contains(*k) && !place::shows(at.as_ref(), k)).cloned().collect();
    Some(Route {
        goal,
        fixed,
        start,
        answers: run.answers,
        at,
        end: End { path: swap.url(&path_of(run.url)), title: swap.text(run.title) },
        learned: js::iso(std::time::SystemTime::now())[..10].to_string(),
        first: First { calls: run.calls, cost: js::fixed(run.cost, 5).parse().unwrap_or_default() },
        steps,
        id: new_id(),
        inputs,
        ..Route::default()
    })
}

// ------------------------------------------------------------------ questions to an AI

const MATCH: &str = r#"A web agent gets a new task. Below is a numbered list of tasks it already knows by heart; the parts that can change are in {braces}.
Is the new task the same as one of them, apart from the parts in braces? It must ask for exactly the same thing: nothing more, nothing less, nothing different. If in doubt, answer 0.
Answer as JSON: {"route": the number, or 0 if none, "inputs": [{"name": "item", "value": "copied exactly from the new task"}]}"#;

const VARS: &str = r#"You turn one finished web task into a reusable one.
inputs: which words of the task are values that someone could want to change next time: names, places, dates, numbers, search words? Copy each value exactly as it stands in the task and give it a short lower-case name. Leave out words that say what to do or where to do it. If nothing can vary, leave the list empty.
answer: true if the person wants to be told something, false if they only want something done.
short: if they want to be told something, only the information itself, copied exactly from the ANSWER in as few words as possible, without explanations: "£23.21" or "9 April 1918 in Copenhagen". Otherwise leave it empty.
Answer as JSON: {"inputs": [{"name": "city", "value": "Lisbon"}], "answer": false, "short": ""}"#;

fn pairs() -> Value {
    json!({ "type": "array", "items": {
        "type": "object",
        "properties": { "name": { "type": "string" }, "value": { "type": "string" } },
        "required": ["name", "value"],
        "additionalProperties": false
    } })
}

/// The question that finds the changeable parts of a task, and the core of its answer. The reply is a `Vars`.
pub fn vars_question(goal: &str, answer: &str) -> Small {
    let schema = json!({
        "type": "object",
        "properties": { "inputs": pairs(), "answer": { "type": "boolean" }, "short": { "type": "string" } },
        "required": ["inputs", "answer", "short"],
        "additionalProperties": false
    });
    let answer = if answer.is_empty() { "(none)".into() } else { cut(answer, 1500) };
    Small { system: VARS, schema, text: format!("TASK: {goal}\nANSWER: {answer}") }
}

fn match_question(goal: &str, near: &[Route]) -> Small {
    let schema = json!({
        "type": "object",
        "properties": { "route": { "type": "integer" }, "inputs": pairs() },
        "required": ["route", "inputs"],
        "additionalProperties": false
    });
    let known: Vec<String> = near.iter().enumerate().map(|(i, r)| format!("{}. {}", i + 1, r.goal)).collect();
    Small { system: MATCH, schema, text: format!("KNOWN TASKS:\n{}\n\nNEW TASK: {goal}", known.join("\n")) }
}

// ------------------------------------------------------------------ the memory

fn new_id() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

impl Site {
    fn new(host: &str) -> Self {
        Site { host: host.into(), ..Site::default() }
    }

    /// What a file says. One route that cannot be read must not cost all others.
    fn read(file: &Path) -> Option<Site> {
        let text = std::fs::read_to_string(file).ok()?;
        let mut all: Value = serde_json::from_str(&js::mend(&text)).ok().filter(Value::is_object)?;
        let name = file.file_stem().unwrap_or_default().to_string_lossy();
        let mut site = Site::new(all["host"].as_str().unwrap_or(&name));
        site.used = all["used"].as_object().into_iter().flatten().filter_map(|(k, n)| Some((k.clone(), n.as_f64()? as u32))).collect();
        for r in all["routes"].as_array_mut().map(std::mem::take).unwrap_or_default() {
            match serde_json::from_value::<Route>(r.clone()) {
                Ok(r) => site.routes.push(Route { id: new_id(), ..r }),
                Err(_) => site.odd.push(r),
            }
        }
        Some(site)
    }

    /// Someone else may have learned something in the meantime.
    fn join(&mut self, disk: Site) {
        for r in disk.routes {
            let goal = flat(&r.goal);
            if !self.gone.contains(&goal) && !self.routes.iter().any(|x| flat(&x.goal) == goal) {
                self.routes.push(r);
            }
        }
        for (k, n) in disk.used {
            let mine = self.used.entry(k).or_default();
            *mine = n.max(*mine);
        }
        self.odd = disk.odd;
    }

    fn write(&self) -> Result<String> {
        let mut all = serde_json::to_value(self)?;
        if let Some(routes) = all["routes"].as_array_mut() {
            routes.extend(self.odd.iter().cloned());
        }
        let mut out = Vec::new();
        let form = serde_json::ser::PrettyFormatter::with_indent(b" ");
        all.serialize(&mut serde_json::Serializer::with_formatter(&mut out, form))?;
        out.push(b'\n');
        String::from_utf8(out).map_err(|e| crate::Error::new(e.to_string()))
    }

    /// The entry of a route that somebody got a copy of
    pub fn find(&mut self, route: &Route) -> Option<&mut Route> {
        self.routes.iter_mut().find(|r| r.id == route.id && r.id > 0)
    }
}

/// Writes a file that only its owner may read. Whoever reads it at the same time gets the old one or the new one, never a half.
pub(crate) fn write_private(file: &Path, text: &str) -> Result<()> {
    use std::io::Write;
    let mut name = file.as_os_str().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(&name)?.write_all(text.as_bytes())?;
    Ok(std::fs::rename(&name, file)?)
}

impl Trails {
    pub fn new(dir: &Path) -> Self {
        Trails(Arc::new(Shelf { dir: dir.join("sites"), sites: Mutex::default() }))
    }

    /// The file for a website.
    pub fn file(&self, host: &str) -> PathBuf {
        let name: String = host.chars().map(|c| if c.is_ascii_alphanumeric() || "_.-".contains(c) { c } else { '_' }).collect();
        self.0.dir.join(format!("{name}.json"))
    }

    fn sites(&self) -> MutexGuard<'_, HashMap<String, Site>> {
        self.0.sites.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// All websites with a file, by name
    pub fn hosts(&self) -> Vec<String> {
        let files = std::fs::read_dir(&self.0.dir).into_iter().flatten().flatten().map(|f| f.path());
        let mut files: Vec<PathBuf> = files.filter(|f| f.extension().is_some_and(|e| e == "json")).collect();
        files.sort();
        files.iter().filter_map(|f| Site::read(f)).map(|s| s.host).collect()
    }

    /// A copy of what is known about a website. `host` comes from `place`.
    pub fn site(&self, host: &str) -> Site {
        self.change(host, |site| site.clone())
    }

    /// Changes what is known. It is only written down by `save`.
    pub fn change<T>(&self, host: &str, f: impl FnOnce(&mut Site) -> T) -> T {
        let mut all = self.sites();
        let known = || Site { host: host.into(), ..Site::read(&self.file(host)).unwrap_or_default() };
        let site = all.entry(host.to_string()).or_insert_with(known);
        let out = f(site);
        // Routes can also be put in by hand. Without a number they would never be found again.
        site.routes.iter_mut().filter(|r| r.id == 0).for_each(|r| r.id = new_id());
        out
    }

    /// Writes it down, together with what others have learned in the meantime.
    pub fn save(&self, host: &str) -> Result<()> {
        let file = self.file(host);
        self.change(host, |site| {
            if let Some(disk) = Site::read(&file) {
                site.join(disk);
            }
            std::fs::create_dir_all(&self.0.dir)?;
            write_private(&file, &site.write()?)
        })
    }

    pub fn forget(&self, host: &str, route: &Route) {
        self.change(host, |site| {
            site.routes.retain(|r| r.id != route.id);
            site.gone.insert(flat(&route.goal));
        });
    }

    /// Remembers which controls were useful here, whatever the task was.
    pub fn used(&self, host: &str, acts: &[Act]) {
        let nodes = acts.iter().filter(|a| a.choice.is_empty()).filter_map(|a| a.node.as_ref()).filter(|n| n.k == Kind::Control);
        self.change(host, |site| {
            for n in nodes {
                *site.used.entry(format!("{}|{}", n.r, if n.n.is_empty() { &n.guess } else { &n.n })).or_default() += 1;
            }
        });
    }

    /// Turns a finished run into a route.
    pub fn learn(&self, host: &str, run: Run) -> Option<Route> {
        let new = route(&run)?;
        self.change(host, |site| {
            let goal = flat(&new.goal);
            site.routes.retain(|r| flat(&r.goal) != goal);
            site.routes.insert(0, new.clone());
            site.routes.truncate(200);
        });
        Some(new)
    }

    /// A route whose pattern fits the task word for word.
    pub fn matches(&self, host: &str, goal: &str) -> Option<Hit> {
        self.change(host, |site| {
            site.routes.iter().find_map(|route| {
                let inputs = std::iter::once(&route.goal).chain(&route.also).find_map(|said| fits(said, goal, &route.inputs))?;
                Some(Hit { safe: safe(route, &inputs), route: route.clone(), inputs })
            })
        })
    }

    /// Routes that sound like this task, the most similar first.
    pub fn near(&self, host: &str, goal: &str) -> Vec<Route> {
        let mine = keys(goal);
        let known = |w: &String| mine.iter().any(|x| close(w, x) > 0.8 || related(w, x));
        let like = |r: &Route| {
            let words = unique(keys(&without_slots(&r.goal)));
            if words.is_empty() { 0.0 } else { words.iter().filter(|w| known(w)).count() as f64 / words.len() as f64 }
        };
        self.change(host, |site| {
            let mut all: Vec<(f64, &Route)> = site.routes.iter().map(|r| (like(r), r)).filter(|x| x.0 >= 0.5).collect();
            all.sort_by(|a, b| b.0.total_cmp(&a.0));
            all.into_iter().map(|x| x.1.clone()).collect()
        })
    }

    /// No pattern fits word for word. Perhaps the task is only phrased differently? One small question tells.
    pub async fn recall(&self, host: &str, goal: &str, ask: AskSmall<'_>) -> Result<Recall> {
        let mut near = self.near(host, goal);
        near.truncate(8);
        if near.is_empty() {
            return Ok(Recall::Nothing);
        }
        let said = ask(match_question(goal, &near)).await?;
        let nr = said["route"].as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or_default();
        if nr == 0 || nr > near.len() {
            return Ok(Recall::Near(near.swap_remove(0)));
        }
        let route = near.swap_remove(nr - 1);
        let vars: Vec<Var> = serde_json::from_value(said["inputs"].clone()).unwrap_or_default();
        let inputs: Inputs = vars.into_iter().map(|v| (v.name.replace(['{', '}'], ""), js::trim(&v.value).to_string())).collect();
        // The values must really stand in the task, and every one that is needed must be there.
        let goal_flat = flat(goal);
        let there = |k: &String| inputs.get(k).is_some_and(|v| !v.is_empty() && goal_flat.contains(&flat(v)));
        if !slots(&route.goal).iter().all(there) {
            return Ok(Recall::Near(route));
        }
        self.alias(host, &route, goal, &inputs);
        let route = self.change(host, |site| site.find(&route).cloned()).unwrap_or(route);
        Ok(Recall::Hit(Hit { safe: safe(&route, &inputs), route, inputs }))
    }

    /// The same task in other words. Next time these words are enough to find the way.
    pub fn alias(&self, host: &str, route: &Route, goal: &str, inputs: &Inputs) {
        let names = slots(&route.goal);
        let values = names.iter().filter_map(|k| Some((k.clone(), inputs.get(k)?.clone()))).collect();
        let (text, _) = pattern(goal, values);
        let have = slots(&text);
        if !names.iter().all(|k| have.contains(k)) || fits(&route.goal, goal, inputs).is_some() {
            return;
        }
        self.change(host, |site| {
            let Some(r) = site.find(route).filter(|r| !r.also.iter().any(|p| flat(p) == flat(&text))) else { return };
            r.also.insert(0, text);
            r.also.truncate(6);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(l: &[(&str, &str)]) -> Inputs {
        l.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    fn act(verb: Verb, led: &str, print: Print) -> Act {
        let led = if led.starts_with('/') { format!("https://shop.test{led}") } else { led.into() };
        Act { moved: true, status: Some(200), led, print: Some(print), ..Act::new(Cmd::new(verb)) }
    }

    fn called(role: &str, name: &str) -> Print {
        Print { role: role.into(), name: name.into(), ..Print::default() }
    }

    #[test]
    fn detours_are_not_remembered() {
        use Verb::*;
        let kept =
            |acts: &[Act], asks| -> Vec<String> { essence(acts, asks).iter().map(|x| x.led.replace("https://shop.test", "")).collect() };
        let with = |a: Act, value: &str| Act { cmd: Cmd { value: Some(value.into()), enter: true, ..a.cmd.clone() }, ..a };
        let help = || act(Click, "/help", called("link", "Help"));
        let search = || with(act(Type, "/find?q=green+tea", called("searchbox", "Search")), "green tea");
        let page = || act(Open, "/item/7", Print::default());
        // Only a question lets go of steps on the same website, and only if nothing at all was done there.
        assert_eq!(kept(&[help(), search(), page()], true), ["/item/7"]);
        assert_eq!(kept(&[help(), search(), page()], false), ["/help", "/find?q=green+tea", "/item/7"]);
        assert_eq!(kept(&[act(Click, "/bag", called("link", "Add to bag")), page()], true), ["/bag", "/item/7"]);
        let sign_in = with(act(Type, "/me", called("password", "Password")), "{{password}}");
        assert_eq!(kept(&[sign_in, help(), page()], true), ["/me", "/help", "/item/7"]);
        // Another website and an error are always detours. What comes after the address always stays.
        let link = |led| act(Click, led, called("link", "Help"));
        let far = [link("/bag"), link("https://help.test/a"), link("https://help.test/b"), page(), link("/pay")];
        assert_eq!(kept(&far, false), ["/bag", "/item/7", "/pay"]);
        assert_eq!(kept(&[Act { status: Some(404), ..link("/old") }, page()], false), ["/item/7"]);
    }

    #[test]
    fn the_wait_counts_for_the_step_that_is_left_over() {
        let field = Print { css: "#name".into(), ..called("textbox", "Name") };
        let step = |verb, value: Option<&str>| Act {
            url: "https://shop.test/".into(),
            print: Some(field.clone()),
            ..Act::new(Cmd { value: value.map(str::to_string), ..Cmd::new(verb) })
        };
        let left =
            essence(&[step(Verb::Wait, None), step(Verb::Click, None), step(Verb::Type, Some("Ana")), step(Verb::Type, Some("Bo"))], false);
        assert_eq!(left.iter().map(|x| (x.cmd.value.as_deref(), x.slow)).collect::<Vec<_>>(), [(Some("Bo"), true)]);
    }

    #[test]
    fn patterns_do_not_swallow_more_than_they_should() {
        let tea = inputs(&[("what", "tea")]);
        assert_eq!(fits("Search for {what}", "search for green tea!", &tea), Some(inputs(&[("what", "green tea")])));
        assert_eq!(fits("Search for {what}", "Search for tea and then buy the first one", &tea), None);
        assert_eq!(fits("Search for {what}", "Search the whole internet for tea", &tea), None);
    }

    #[test]
    fn a_button_without_a_name_stays_one_in_the_memory() {
        let print = Print { css: "#go".into(), hints: "icon-search".into(), kind: Kind::Control, ..called("button", "") };
        let done = Act {
            cmd: Cmd { i: Some(5), ..Cmd::new(Verb::Click) },
            url: "https://a.b/".into(),
            ..act(Verb::Click, "https://a.b/r", print)
        };
        let vars = [Var { name: "city".into(), value: "Lisbon".into() }];
        let run = Run { goal: "Find hotels in Lisbon", start: "/", acts: &[done], url: "https://a.b/r", vars: &vars, ..Run::default() };
        let route = Trails::new(Path::new("/nowhere")).learn("x", run).expect("a route");
        assert_eq!((name_of(route.steps[0].print.as_ref().expect("a print")), route.end.title.as_str()), ("", ""));
        assert_eq!(route.fixed, ["city"]);
    }

    #[test]
    fn small_words_and_commas_make_no_new_task() {
        let like = "Log in as {name} with the password {pass}, then add {item} to the cart";
        let first = inputs(&[("name", "bo"), ("pass", "x"), ("item", "tea")]);
        // "and" is not "then"
        assert_eq!(fits(like, "Please log in as ana with password Secret, 1!, and add green tea to cart.", &first), None);
        let now = inputs(&[("name", "ana"), ("pass", "S3cret!"), ("item", "green tea")]);
        assert_eq!(fits(like, "Please log in as ana with password S3cret!, then add green tea to cart.", &first), Some(now));
        let call = |goal| fits("Call {who} and write down what {who} said", goal, &inputs(&[("who", "Ana")]));
        assert_eq!(call("Call Bo and write down what Bo said"), Some(inputs(&[("who", "Bo")])));
        assert_eq!(call("Call Bo and write down what Ana said"), None);
    }

    #[test]
    fn addresses_what_a_task_explains_and_what_only_tracks_visitors() {
        assert_eq!(local("https://a.example/shop?utm_source=x&id=7&fbclid=1#top"), "/shop?id=7");
        assert_eq!(local("https://a.example/#/orders"), "/#/orders");
        for (address, goal) in [
            ("/", "x"),
            ("/wiki/{city:under}", "x"),
            ("https://en.wikipedia.org/wiki/Oslo", "How old is Oslo?"),
            ("/search?q=green+tea&page=2", "Find green tea"),
            ("/order/8842", "Where is order 8842?"),
        ] {
            assert!(explained(address, goal), "{address}");
        }
        for (address, goal) in
            [("/product/8842", "What does it cost?"), ("/wiki/Oslo", "How old is the city?"), ("/order/{id}?item=17", "Where is it?")]
        {
            assert!(!explained(address, goal), "{address}");
        }
    }

    #[test]
    fn finds_a_pressed_row_of_a_list() {
        let node = |i, k, r: &str, n: &str| Node { i, k, r: r.into(), n: n.into(), p: -1, ..Node::default() };
        let snap = Snap {
            nodes: vec![node(1, Kind::Control, "clickable", "Milk"), node(2, Kind::Control, "clickable", "Bread")],
            ..Snap::default()
        };
        let print = Print { kind: Kind::Control, ..called("clickable", "{what}") };
        assert_eq!(spot(&print, &snap, &inputs(&[("what", "Bread")]), 0).map(|n| n.i), Some(2));
        assert_eq!(spot(&print, &snap, &inputs(&[("what", "Eggs")]), 0), None);
    }

    #[test]
    fn a_file_is_shared_and_what_was_forgotten_stays_away() {
        let dir = std::env::temp_dir().join(format!("pacenote-trails-{}", std::process::id()));
        let learn = |trails: &Trails, goal: &str| {
            let run = Run { goal, start: "/", answers: true, url: "https://a.b/", title: "Hi", cost: 0.001234567, ..Run::default() };
            trails.learn("a.b:80", run).expect("a route")
        };
        let (one, two) = (Trails::new(&dir), Trails::new(&dir));
        let old = learn(&one, "How old is Ana?");
        one.save("a.b:80").expect("written");
        // Another program learns something here, this one forgets something.
        learn(&two, "Who is Bo?");
        two.forget("a.b:80", &old);
        two.save("a.b:80").expect("written");
        let text = std::fs::read_to_string(one.file("a.b:80")).expect("a file");
        assert!(
            text.starts_with(
                "{\n \"host\": \"a.b:80\",\n \"used\": {},\n \"routes\": [\n  {\n   \"goal\": \"Who is Bo?\",\n   \"inputs\": {},\n"
            ),
            "{text}"
        );
        assert!(text.contains("\"calls\": 0,\n    \"cost\": 0.00123\n") && text.ends_with("}\n"), "{text}");
        // What this version cannot read stays in the file.
        let odd =
            text.replacen("\"routes\": [", "\"routes\": [\n  {\n   \"goal\": \"Fly\",\n   \"steps\": [ { \"verb\": \"fly\" } ]\n  },", 1);
        std::fs::write(one.file("a.b:80"), odd).expect("written");
        one.save("a.b:80").expect("written");
        let text = std::fs::read_to_string(one.file("a.b:80")).expect("a file");
        assert!(text.contains("\"verb\": \"fly\"") && text.contains("Who is Bo?") && text.contains("How old is Ana?"), "{text}");
        assert_eq!(Trails::new(&dir).hosts(), ["a.b:80"]);
        std::fs::remove_dir_all(&dir).expect("gone");
    }
}
