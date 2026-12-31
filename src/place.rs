//! Where the answer stood. A question that an AI answered once can be answered again without one:
//! the page is opened as always, and the answer is read at the same place, next to the same label,
//! under the same heading.
//!
//! Reading the wrong thing would be worse than asking the AI again, so:
//! - All places where the answer stood are remembered, and all that are there today must agree.
//! - A place only counts if a label explains it, or if everything around it looks as it did.
//! - The place must have to do with the question. If it does not, the AI is asked once more,
//!   and only when both say the same new thing is the place trusted.
//! - Questions about "the cheapest" or "the next one" are new questions every day.
//! - Lists of values are never remembered: tomorrow there may be one more.

use crate::compare::{most, number};
use crate::js::{self, cut, len, spaced as flat};
use crate::outline::{Line, Outline, is_inside, lines, outline};
use crate::trail::{is_wordy, unique};
use crate::words::{close, code_keys, keys, related, words};
use crate::{Kind, Snap};
use fancy_regex::Regex as Fancy;
use indexmap::IndexMap;
use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::cell::{OnceCell, RefCell};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::LazyLock;

/// One place on a page: what stands before, after and around the answer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Place {
    pub before: String,
    pub after: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cut_left: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cut_right: bool,
    pub shape: String,
    pub near: Vec<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub only: bool,
}

/// One piece of an answer and the places where it stood
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Found {
    pub was: String,
    pub sure: bool,
    pub places: Vec<Place>,
}

/// Where the answer stood: the sentence with its pieces taken out, and the places of the pieces
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spot {
    pub say: String,
    /// the answer in the form of a schema, with the pieces taken out
    #[serde(skip_serializing_if = "Option::is_none")]
    pub form: Option<Value>,
    /// which form that is
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    pub facts: Vec<Found>,
}

/// What `remember` has to know besides the page and the answer
#[derive(Clone, Copy, Default)]
pub struct Asked<'a> {
    pub goal: &'a str,
    pub inputs: Option<&'a IndexMap<String, String>>,
    /// the answer in the form of a schema
    pub data: Option<&'a Value>,
    pub tag: &'a str,
    /// what was remembered before
    pub old: Option<&'a Spot>,
}

/// An answer that was read without an AI
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reread {
    /// only true if nobody has to look again
    pub sure: bool,
    pub answer: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub i: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    /// the labels of the place, a good hint for whoever has to look again
    pub words: String,
    /// the place in words
    #[serde(rename = "where")]
    pub place: String,
}

// ------------------------------------------------------------------ patterns

type Pattern = LazyLock<Regex>;
type Slow = LazyLock<Fancy>;

/// 1,234.5 and 1 234.5 and 19:47 are one number each.
const NUMBER: &str = r"(?:(?<!\d)\d{1,3}(?: \d{3})+(?:[.,]\d+)?(?!\d)|\d+(?:[.,:]\d+)*)";
const VERSION: &str = r"v?\d+(?:\.\d+)+(?:[-+.~_]?[a-z\d]+)*";
/// No letter and no digit before or after it. The classes are written so that they do not have to be
/// worked out again for small and capital letters, which takes longer than all the rest of a pattern.
const BEFORE: &str = r"(?<!(?-i:[\p{L}\p{N}]))";
const AFTER: &str = r"(?!(?-i:[\p{L}\p{N}]))";

static DATE: LazyLock<String> = LazyLock::new(|| {
    let month = r"(?:jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\.?";
    let clock = r"(?:,? (?:at )?\d\d?:\d\d(?::\d\d)?(?: ?(?:UTC|GMT|Z|am|pm|a\.m\.|p\.m\.))?)?";
    let iso = r"\d{4}-\d\d-\d\d(?:T\d\d:\d\d(?::\d\d(?:\.\d+)?)?(?:Z|[+-]\d\d:?\d\d)?)?";
    let nth = "(?:st|nd|rd|th)";
    // "2 May 2020" is not the month May 2020.
    let alone = format!(r"(?<!\d )(?<!\d{nth} )");
    format!(r"(?:{iso}{clock}|\d{{1,2}}{nth}? {month},? \d{{4}}{clock}|{month} \d{{1,2}}{nth}?,? \d{{4}}{clock}|{alone}{month} \d{{4}})")
});
/// Any word for a day. Beside an answer it says nothing: "3 days ago" is "last week" soon.
static DAY: LazyLock<String> = LazyLock::new(|| {
    let ago = r"(?:\d+|an?|one|two|few) (?:second|minute|hour|day|week|month|year)s? ago";
    let week = "(?:mon|tues|wednes|thurs|fri|satur|sun)day";
    format!("(?:{}|{ago}|last (?:week|month|year)|yesterday|today|just now|{week})", *DATE)
});

static NUMBERS: Slow = LazyLock::new(|| js::fancy(NUMBER, ""));
static DAYS: Slow = LazyLock::new(|| js::fancy(&format!("{BEFORE}{}{AFTER}", *DAY), "iu"));
/// Fingerprints, such as 4f2e9a1
static HASHES: Slow = LazyLock::new(|| js::fancy(&format!(r"{BEFORE}(?=[a-f]*\d)(?=\d*[a-f])[\da-f]{{7,}}{AFTER}"), "iu"));
static IS_DATE: Slow = LazyLock::new(|| js::fancy(&format!("^{}$", *DATE), "i"));
static HAS_DATE: Slow = LazyLock::new(|| js::fancy(&DATE, "i"));
static IS_VERSION: Pattern = LazyLock::new(|| js::re(&format!("^{VERSION}$"), "i"));
/// `{name}`, and also `{#}` for a number, `{@}` for a day and `{%}` for a fingerprint
static SIGN: Pattern = LazyLock::new(|| js::re(r"\{[\w#@%]+\}", ""));
static SLOT: Pattern = LazyLock::new(|| js::re(r"\{(\w+)\}", ""));
static SAYS: Pattern = LazyLock::new(|| js::re(r"\p{L}{2}|\{\w+\}", "u"));
static LETTER: Pattern = LazyLock::new(|| js::re(r"\p{L}", "u"));
static LETTERS: Pattern = LazyLock::new(|| js::re(r"\p{L}+", "u"));

/// Not an answer, only the lack of one
static NOTHING: Pattern = LazyLock::new(|| {
    js::re(
        r"^(n\/?a|none|null|undefined|nan|unknown|unavailable|not (yet )?(available|known|set|specified)|unspecified|no data|loading|please wait|tba|tbd|coming soon|see |-+$)",
        "i",
    )
});
/// Which one is meant depends on the day.
static MOVES: Pattern =
    LazyLock::new(|| js::re(r"\b(\w{3,}est|first|second|third|last|previous|top|new|next|upcoming|recent(ly)?|tomorrow|yesterday)\b", "i"));
static NOW: Pattern =
    LazyLock::new(|| js::re(r"\b(current(ly)?|now|today'?s?|tonight|this (?:week|month|year|morning|evening|weekend))\b", "i"));
static WINDOW: Pattern = LazyLock::new(|| js::re(r"\b(last|past|previous|next) (?:\d+|few|couple of) \w+", "i"));
/// Words of an answer that say nothing by themselves. "Not", "about" and "until" are not among them.
static PLAIN: Pattern = LazyLock::new(|| {
    js::re(
        r"^(a|an|the|of|in|on|at|to|by|for|from|and|or|with|as|is|are|was|were|be|been|has|have|had|it|its|he|she|they|his|her|their|this|that|there|you|your|which|who|&|\+|[-–—/|·•:;,.]+)$",
        "i",
    )
});
static JOINS: Pattern = LazyLock::new(|| js::re(r"^[\s,;/|&+•·]*(?:and|or)?[\s,;/|&+•·]*$", "i"));

/// What an answer looks like can be enough: a price answers "how much", a date answers "when".
fn is_kind(fact: &str, goal: &str) -> bool {
    static KINDS: LazyLock<[(Regex, Regex); 3]> = LazyLock::new(|| {
        let about = |words: &str| js::re(words, "i");
        [
            (
                js::re(r"[$€£¥₹]|\b(eur|usd|gbp)\b", "i"),
                about(r"\b(cost|price|pay|fee|fare|how much|cheap|expensive|worth|total|balance|amount|kostet|preis|precio|prix)\w*"),
            ),
            (js::re(r"^\D{0,2}\d+(\.\d+){1,3}\b", ""), about(r"\b(version|release)\b")),
            (js::re(r"^\d{1,2}[:.]\d\d\b", ""), about(r"\b(when|time|hours?|open|close)\b")),
        ]
    });
    static WHEN: Pattern = LazyLock::new(|| js::re(r"\b(when|date|day|born|died|released?|published)\b", "i"));
    KINDS.iter().any(|(looks, about)| about.is_match(goal) && looks.is_match(&js::units(fact)))
        || (WHEN.is_match(goal) && HAS_DATE.is_match(fact).unwrap_or(false))
}

fn low(s: &str) -> String {
    flat(s).to_lowercase()
}
fn has_digit(s: &str) -> bool {
    s.bytes().any(|b| b.is_ascii_digit())
}
fn has_slot(s: &str) -> bool {
    SLOT.is_match(s)
}
fn without_signs(t: &str) -> String {
    SIGN.replace_all(t, " ").into_owned()
}
/// Takes the signs off that have a meaning in a pattern.
fn escaped(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if ".*+?^${}()|[]\\".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A text that has to stand somewhere as a word of its own, in small or capital letters
struct Whole(Option<Regex>);

impl Whole {
    fn new(text: &str) -> Whole {
        Whole(Regex::new(&format!("(?i){}", regex::escape(text))).ok())
    }
    fn find(&self, text: &str, mut from: usize) -> Option<(usize, usize)> {
        loop {
            let m = self.0.as_ref()?.find_at(text, from)?;
            let first = text[m.start()..].chars().next()?;
            let before = text[..m.start()].chars().next_back().is_some_and(is_wordy);
            if !before && !text[m.end()..].chars().next().is_some_and(is_wordy) {
                return Some((m.start(), m.end()));
            }
            from = m.start() + first.len_utf8();
        }
    }
    fn replace(&self, text: String, with: &str) -> String {
        let mut out = String::new();
        let mut done = 0;
        while let Some((from, to)) = self.find(&text, done) {
            out += &text[done..from];
            out += with;
            done = to;
        }
        if done == 0 { text } else { out + &text[done..] }
    }
}

// ------------------------------------------------------------------ the page as the question sees it

/// What tells a place from the others, in the order in which `Place::near` holds it
const OWN: usize = 0;
const HEAD: usize = 1;
const ROW: usize = 2;
const PREV: usize = 3;
const NEXT: usize = 4;
const NTH: usize = 5;
const MORE: usize = 6;
const GROUP: usize = 7;
const LOOK: usize = 8;
const UNDER: usize = 9;
/// stands for whatever there is
const ANY: &str = "*";

/// A place from a damaged file may know less.
fn near(p: &Place, what: usize) -> &str {
    p.near.get(what).map_or("", String::as_str)
}

/// Everything around a line: its column, its row, its neighbours, its heading
struct Around {
    near: [String; 10],
    /// how many rows its list has
    rows: usize,
}

/// The lines that belong together, and which of them look alike
#[derive(Default)]
struct Row {
    row: Vec<usize>,
    alike: HashMap<String, Vec<usize>>,
}

/// What stands at one place today
#[derive(Default)]
struct Read {
    /// false if nothing looks like it
    there: bool,
    sure: bool,
    text: String,
    i: Option<u32>,
}

/// The page, the question, the inputs of the task, and the numbers that belong to the question ("room 101")
struct Context<'a> {
    o: &'a Outline<'a>,
    inputs: &'a IndexMap<String, String>,
    /// the inputs, long ones first, and how to find them in a text
    list: Vec<(&'a str, Whole)>,
    keep: HashSet<String>,
    lines: Vec<Line>,
    low: Vec<String>,
    goal: String,
    goal_keys: Vec<String>,
    /// words of the question that can explain a line
    ask: Vec<String>,
    is_version: bool,
    // What was worked out once, by line or by node
    around: Vec<OnceCell<Around>>,
    labels: Vec<OnceCell<String>>,
    rows: Vec<OnceCell<Row>>,
    sizes: Vec<OnceCell<usize>>,
    heads: Vec<OnceCell<HashMap<i32, usize>>>,
    under: Vec<OnceCell<String>>,
    tests: RefCell<HashMap<String, Option<Rc<Fancy>>>>,
}

fn cells<T>(n: usize) -> Vec<OnceCell<T>> {
    (0..n).map(|_| OnceCell::new()).collect()
}

impl<'a> Context<'a> {
    fn new(o: &'a Outline<'a>, goal: &str, inputs: &'a IndexMap<String, String>) -> Context<'a> {
        static RELEASE: Pattern = LazyLock::new(|| js::re(r"\b(version|release)\b", "i"));
        let mut list: Vec<_> = inputs.iter().filter(|(_, v)| len(v) > 1 && !flat(v).is_empty()).collect();
        list.sort_by_key(|(_, v)| Reverse(len(v)));
        let lines = lines(o);
        let mut c = Context {
            o,
            inputs,
            list: list.into_iter().map(|(k, v)| (k.as_str(), Whole::new(&flat(v)))).collect(),
            keep: NUMBERS.find_iter(goal).flatten().map(|m| m.as_str().to_string()).collect(),
            low: lines.iter().map(|l| l.text.to_lowercase()).collect(),
            goal: String::new(),
            goal_keys: Vec::new(),
            ask: Vec::new(),
            is_version: false,
            around: cells(lines.len()),
            labels: cells(lines.len()),
            rows: cells(o.nodes.len()),
            sizes: cells(o.nodes.len()),
            heads: cells(o.nodes.len()),
            under: cells(o.nodes.len()),
            tests: RefCell::default(),
            lines,
        };
        c.goal = js::narrow(&without_signs(&c.slot(goal)));
        c.is_version = RELEASE.is_match(&c.goal);
        c.goal_keys = keys(&c.goal);
        // A word that stands in every other line explains none of them.
        let often = (0.03 * c.low.len() as f64).max(12.0);
        let explains = |w: &String| c.low.iter().filter(|t| t.contains(w.as_str())).count() as f64 <= often;
        c.ask = unique(c.goal_keys.clone()).into_iter().filter(explains).collect();
        c
    }

    /// Puts the names of the inputs in place of their values.
    fn slot(&self, text: &str) -> String {
        self.list.iter().fold(text.to_string(), |t, (k, v)| v.replace(t, &format!("{{{k}}}")))
    }

    /// The words around an answer as they stand there on any day and for any input: "Built by {name} on {@}"
    fn frame(&self, text: &str) -> String {
        let text = self.slot(text);
        // Texts, and signs that nothing is done with any more
        let mut parts = vec![(false, text)];
        parts = split(parts, |t| SLOT.find_iter(t).map(|m| (m.start(), m.end(), None)).collect());
        let found = |test: &Fancy, t: &str, keep: &dyn Fn(&str) -> bool, sign| {
            let new = test.find_iter(t).map_while(|m| m.ok()).filter(|m| !keep(m.as_str()));
            new.map(|m| (m.start(), m.end(), Some(sign))).collect::<Vec<_>>()
        };
        let of_goal = |d: &str| self.goal.contains(d);
        parts = split(parts, |t| if may_name_a_day(t) { found(&DAYS, t, &of_goal, "{@}") } else { Vec::new() });
        parts = split(parts, |t| if has_digit(t) { found(&HASHES, t, &of_goal, "{%}") } else { Vec::new() });
        parts = split(parts, |t| if has_digit(t) { found(&NUMBERS, t, &|d| self.keep.contains(d), "{#}") } else { Vec::new() });
        parts.into_iter().map(|(_, t)| t).collect()
    }

    /// The same as a pattern
    fn pattern(&self, text: &str) -> String {
        let mut out = String::new();
        let mut done = 0;
        let plain = |t: &str| escaped(t).replace(' ', r"\s+");
        for m in SIGN.find_iter(text) {
            out += &plain(&text[done..m.start()]);
            done = m.end();
            match m.as_str() {
                "{#}" => out += NUMBER,
                "{@}" => out += &DAY,
                "{%}" => out += r"[\da-f]{7,}",
                p => out += &escaped(&flat(self.inputs.get(&p[1..p.len() - 1]).map_or(p, String::as_str))),
            }
        }
        out + &plain(&text[done..])
    }

    /// A neighbour as it looks on any day. What holds an input is only {its name}.
    fn mark(&self, text: &str) -> String {
        let t = self.frame(&flat(text));
        let mut has: Vec<String> = self.list.iter().map(|(k, _)| format!("{{{k}}}")).filter(|k| t.contains(k.as_str())).collect();
        has.sort();
        if has.is_empty() { cut(&t.to_lowercase(), 80) } else { has.concat() }
    }

    /// "£23.21" is £# and "3 kg" is # a: today the same must stand there. Names and longer texts may be anything.
    fn shape(&self, s: &str) -> String {
        let t = flat(s);
        if !has_digit(&t) {
            return "text".into();
        }
        if IS_DATE.is_match(&t).unwrap_or(false) {
            return "date".into();
        }
        if self.is_version && IS_VERSION.is_match(&t) {
            return "version".into();
        }
        let l = NUMBERS.try_replacen(&t, 0, "#").map_or_else(|_| t.clone(), |x| x.into_owned());
        let l: Vec<&str> = l.split(' ').collect();
        let digits = t.bytes().filter(u8::is_ascii_digit).count();
        let begins = t.chars().take(3).filter(|c| is_letter(*c)).count() == 3;
        if l.len() > 3 || (begins && t.chars().filter(|c| is_letter(*c)).count() > digits) {
            return "text".into();
        }
        let word = |w: &&str| {
            let x = LETTERS.replace_all(w, "a").into_owned();
            if changes(&x) > 1 { "code".into() } else { x }
        };
        l.iter().map(word).collect::<Vec<_>>().join(" ")
    }

    // ---------------------------------------------------------------- what stands around a line

    fn around(&self, u: usize) -> &Around {
        self.around[u].get_or_init(|| self.look_around(u))
    }

    /// What a line says about its neighbours. A field is known by its name, not by its value.
    fn label(&self, u: usize) -> &str {
        self.labels[u].get_or_init(|| {
            let x = &self.o.nodes[self.lines[u].at];
            let says = if x.k == Kind::Control && !x.v.is_empty() { &x.n } else { &self.lines[u].text };
            self.mark(if says.is_empty() { &x.guess } else { says })
        })
    }

    /// The heading above
    fn under(&self, section: Option<usize>) -> &str {
        section.map_or("", |s| self.under[s].get_or_init(|| self.mark(&self.o.nodes[s].n)))
    }

    /// Does this line stand inside of a box?
    fn is_in(&self, u: usize, around: usize) -> bool {
        self.lines.get(u).is_some_and(|l| is_inside(self.o.nodes, l.at, around))
    }

    /// The lines inside a box, and which of them look alike
    fn row(&self, u: usize, item: usize) -> &Row {
        self.rows[item].get_or_init(|| {
            let from = (0..u).rev().take_while(|k| self.is_in(*k, item)).last().unwrap_or(u);
            let to = (u + 1..self.lines.len()).take_while(|k| self.is_in(*k, item)).last().unwrap_or(u);
            self.sorted((from..=to).collect())
        })
    }

    fn sorted(&self, list: Vec<usize>) -> Row {
        let row: Vec<usize> = list.into_iter().filter(|k| !self.label(*k).is_empty()).collect();
        let mut alike: HashMap<String, Vec<usize>> = HashMap::new();
        for k in &row {
            let shape = self.shape(&self.lines[*k].text);
            if shape != "text" {
                alike.entry(shape).or_default().push(*k);
            }
        }
        Row { row, alike }
    }

    /// Not in a row: what stands close to it.
    fn close_to(&self, u: usize) -> Row {
        let heading = |k: &usize| self.o.nodes[self.lines[*k].at].k == Kind::Heading;
        let said = |k: &usize| !self.label(*k).is_empty();
        let mut list: Vec<usize> = (0..u).rev().take_while(|k| !heading(k)).filter(said).take(3).collect();
        list.reverse();
        list.push(u);
        list.extend((u + 1..self.lines.len()).take_while(|k| !heading(k)).filter(said).take(3));
        self.sorted(list)
    }

    fn look_around(&self, u: usize) -> Around {
        let (nodes, info) = (self.o.nodes, &self.o.info);
        let at = self.lines[u].at;
        let n = &nodes[at];
        // Its row. A row that holds nothing else belongs to the row around it.
        let mut rows = 0;
        let mut item = info[at].item;
        while let Some(i) = item {
            let row = self.row(u, i);
            if let Some(list) = info[i].list {
                rows = rows.max(self.size(list));
            }
            if row.row.len() > 1 {
                break;
            }
            item = info[i].item;
        }
        let close;
        let Row { row, alike } = match item {
            Some(i) => self.row(u, i),
            None => {
                close = self.close_to(u);
                &close
            }
        };
        let before = row.iter().rfind(|k| **k < u);
        let next = row.iter().find(|k| **k > u);
        let like = alike.get(&self.shape(&self.lines[u].text)).map_or(&[][..], Vec::as_slice);
        let place = like.iter().position(|k| *k == u).map_or(0, |k| k + 1);
        let more = next.map(|k| &nodes[self.lines[*k].at]).is_some_and(|a| a.k == n.k && a.r == n.r && a.x == n.x && a.p == n.p);
        // The first line names the row, unless a heading does, or the row is half the page.
        let section = info[at].section;
        let names = |i: usize| rows >= 3 && row.len() <= 12 && row[0] < u && !section.is_some_and(|s| is_inside(nodes, s, i));
        let first = item.filter(|i| names(*i)).map(|_| row[0]);
        let (head, group) = self.titles(u, item.map(|i| (i, row[0])));
        let label = |k: Option<usize>| k.map_or(String::new(), |k| self.label(k).to_string());
        let mut near: [String; 10] = Default::default();
        near[OWN] = if n.k == Kind::Control && !n.v.is_empty() { self.mark(&n.n) } else { String::new() };
        near[HEAD] = head;
        near[ROW] = label(first);
        near[PREV] = label(before.copied());
        near[NEXT] = label(next.copied());
        near[NTH] = if like.len() > 1 { format!("{place}/{}", like.len()) } else { String::new() };
        near[MORE] = if more { "+".into() } else { String::new() };
        near[GROUP] = group;
        near[LOOK] = if n.k == Kind::Text && !n.x.is_empty() { self.mark(&zeros(&n.x)) } else { String::new() };
        near[UNDER] = self.under(section).into();
        Around { near, rows }
    }

    /// How many rows a list has
    fn size(&self, list: usize) -> usize {
        let is_row = |(k, n): (usize, &crate::Node)| n.r == "item" && self.o.info[k].list == Some(list);
        *self.sizes[list].get_or_init(|| self.o.nodes.iter().enumerate().filter(|x| is_row(*x)).count())
    }

    /// In a table: the title of the column, and the title above a group of rows. `row` is the row and its first line.
    fn titles(&self, u: usize, row: Option<(usize, usize)>) -> (String, String) {
        let (nodes, info) = (self.o.nodes, &self.o.info);
        let at = self.lines[u].at;
        let (Some(column), Some(mut table)) = (nodes[at].c, info[at].list) else { return Default::default() };
        while let Some(p) = nodes[table].parent().filter(|p| nodes[*p].r == "table") {
            table = p;
        }
        let heads = self.heads[table].get_or_init(|| {
            let mut heads = HashMap::new();
            for (i, x) in nodes.iter().enumerate().filter(|(_, x)| x.th.is_some_and(|n| n > 0)) {
                if let Some(c) = x.c.filter(|_| is_inside(nodes, i, table)) {
                    heads.entry(c).or_insert(i);
                }
            }
            heads
        });
        let head = heads.get(&column).filter(|k| **k != at).map(|k| &nodes[*k]);
        let head = head.map_or(String::new(), |x| self.mark(if x.t.is_empty() { &x.n } else { &x.t }));
        let mut group = String::new();
        if let Some((_, first)) = row.filter(|_| column > 0) {
            for g in (0..first).rev().take(60).take_while(|g| self.is_in(*g, table)) {
                let around = info[self.lines[g].at].item.filter(|_| nodes[self.lines[g].at].c == Some(0));
                let alone = |it: usize| !(g > 0 && self.is_in(g - 1, it)) && !self.is_in(g + 1, it);
                if around.is_some_and(alone) {
                    group = self.label(g).into();
                    break;
                }
            }
        }
        (head, group)
    }

    // ---------------------------------------------------------------- what a place has to do with the question

    /// Does a label use a word of the question?
    fn asked(&self, label: &str) -> bool {
        let about = |w: &String| self.ask.iter().any(|q| same(w, q));
        !label.is_empty() && label != ANY && keys(&without_signs(label)).iter().any(about)
    }

    /// How much does this place have to do with the question? "Release date" a lot, if somebody asks when it was released.
    fn fits(&self, p: &Place, fact: &str) -> usize {
        let is_number = |w: &str| w.bytes().all(|b| b.is_ascii_digit());
        let words: Vec<String> =
            keys(&without_signs(&format!("{} {fact}", said_around(p)))).into_iter().filter(|w| !is_number(w)).collect();
        let look = code_keys(&without_signs(near(p, LOOK)));
        let hit = |q: &String| match () {
            _ if words.contains(q) => 2,
            _ if look.contains(q) || words.iter().any(|w| same(w, q)) => 1,
            _ => 0,
        };
        self.ask.iter().map(hit).sum::<usize>() + usize::from(is_kind(fact, &self.goal))
    }

    /// All places on the page where a fact stands and can be found again
    fn places_of(&self, fact: &str) -> Vec<Place> {
        let want = flat(fact);
        let test = Whole::new(&want);
        let goal = WINDOW.replace_all(&self.goal, " ");
        let all = |test: &Regex| test.find_iter(&goal).map(|m| m.as_str().to_lowercase()).collect::<Vec<_>>();
        let (moving, now) = (all(&MOVES), all(&NOW));
        let shape = self.shape(&want);
        let mut found: Vec<Place> = Vec::new();
        for (u, l) in self.lines.iter().enumerate() {
            let Some((from, to)) = test.find(&l.text, 0) else { continue };
            let (left, right) = (&l.text[..from], &l.text[to..]);
            let Around { near, rows } = self.around(u);
            if *rows >= 3 && !(moving.is_empty() && now.is_empty()) {
                // "The first bank holiday": which row that is changes with time. Only a row that says so itself can be trusted.
                let text = format!("{} {left} {right}", near.join(" ")).to_lowercase();
                let says = |l: &[String]| l.iter().any(|w| text.contains(w.as_str()));
                let named = || [&near[ROW], &near[PREV], &near[OWN], left].iter().any(|t| self.asked(t));
                if if moving.is_empty() { !says(&now) && !named() } else { !says(&moving) } {
                    continue;
                }
            }
            let (l, r) = (len(left), len(right));
            let p = Place {
                before: self.frame(js::slice(left, l.saturating_sub(60), l)),
                after: self.frame(js::slice(right, 0, 60)),
                cut_left: l > 60,
                cut_right: r > 60,
                shape: shape.clone(),
                near: near.to_vec(),
                only: false,
            };
            if !found.contains(&p) {
                found.push(p);
            }
        }
        let mut l: Vec<(usize, Place)> = found.into_iter().map(|p| (self.fits(&p, &want), p)).collect();
        l.sort_by_key(|(fit, p)| Reverse(200 * *fit as i64 - len(&p.before) as i64 - len(&p.after) as i64));
        // Where one place is explained by the question, those that are not are there by chance. The same if there are very many.
        let any = l.first().is_some_and(|x| x.0 < 1) && l.len() <= 12;
        let mut out: Vec<Place> = Vec::new();
        for (_, p) in l.into_iter().filter(|x| x.0 > 0 || any).take(12) {
            let Some(mut p) = self.ways(&p).into_iter().find(|w| self.leads(w, &want)) else { continue };
            if !p.near[PREV].is_empty() && p.near[PREV] != ANY {
                p.only = true;
                p.only = self.leads(&p, &want);
            }
            if !out.contains(&p) {
                out.push(p);
            }
            if out.len() == 4 {
                break;
            }
        }
        out
    }

    /// What is needed to find a place again? Words that explain the answer are enough: "Released: May 14" is the same
    /// place whatever stands beside it. Without such words everything around has to look the same.
    /// The first of these ways that finds only this one place is taken.
    fn ways(&self, p: &Place) -> Vec<Place> {
        static LABEL: Pattern =
            LazyLock::new(|| js::re(r"(?:^|[.;,|•·] ?|\s)((?:[^\s.;:|•·]+ ){0,3}[^\s.;:|•·]*\p{L}[^\s.;:|•·]*: ?)$", "u"));
        static END: Pattern = LazyLock::new(|| js::re(r"^ ?(?:[(\[|–—]|\{[#@]\})", ""));
        let strict = p.shape != "text";
        let [own, head, row, prev, under] = [OWN, HEAD, ROW, PREV, UNDER].map(|i| p.near[i].as_str());
        // Only these neighbours count. What follows a text always does, if it is more of the same.
        let only = |keep: &[usize]| -> Vec<String> {
            let stays = |i: usize, x: &str| match i {
                OWN | HEAD | ROW | UNDER => true,
                MORE => !strict,
                GROUP => self.asked(x),
                _ => false,
            };
            p.near.iter().enumerate().map(|(i, x)| if keep.contains(&i) || stays(i, x) { x.clone() } else { ANY.into() }).collect()
        };
        let short = |before: &str, after: &str, keep: &[usize]| Place {
            before: before.into(),
            after: after.into(),
            cut_left: p.cut_left || len(before) < len(&p.before),
            cut_right: p.cut_right || len(after) < len(&p.after),
            shape: p.shape.clone(),
            near: only(keep),
            only: p.only,
        };
        // A heading that has nothing to do with the question may be another one tomorrow.
        let free = !under.is_empty() && !has_slot(under) && !self.asked(under);
        let mut out = Vec::new();
        let mut add = |explained: bool, way: Place| {
            if explained && free {
                let mut other = way.clone();
                other.near[UNDER] = ANY.into();
                out.push(other);
            }
            out.push(way);
        };
        if strict {
            // "Released: May 14, 2026"
            if let Some(label) = LABEL.captures(&p.before).and_then(|c| c.get(1)) {
                add(self.asked(label.as_str()), short(label.as_str(), "", &[]));
            }
            // "... its area is 1,285 km2": from the word that explains it up to the answer.
            let bits = pieces(&p.before);
            if let Some(at) = bits.iter().rposition(|w| self.asked(w)).filter(|at| bits.len() - at < 12) {
                add(true, short(&bits[at..].concat(), "", &[]));
            }
            let then = pieces(&p.after);
            if let Some(to) = then.iter().position(|w| self.asked(w)).filter(|to| *to < 8) {
                add(true, short("", &then[..=to].concat(), &[]));
            }
            // The only date in the row "Born".
            if [own, head, row].iter().any(|x| self.asked(x)) {
                add(true, short("", "", &[]));
            }
            if self.asked(prev) {
                add(true, short("", "", &[PREV, NTH]));
            }
        } else if p.before.is_empty() && [own, head, row, prev].iter().any(|x| self.asked(x)) {
            // "Peruvian sol (PEN)", "Lima 12°S 77°W": the name ends where a number or a bracket begins.
            if let Some(end) = END.find(&p.after) {
                add(true, short("", end.as_str(), &[PREV]));
            }
        }
        let same = |near: Vec<String>| Place { near, ..p.clone() };
        if SAYS.is_match(&format!("{}{}", p.before, p.after)) {
            add(false, same(only(&[])));
        }
        // The label right before it
        let explains = self.asked(prev);
        if SAYS.is_match(prev) && !prev.contains('{') && (prev.ends_with(':') || explains) {
            let price = p.shape.contains(['$', '€', '£', '¥', '₹']);
            add(explains, same(only(if price { &[PREV, NTH] } else { &[PREV] })));
        }
        // No label, but the page's own name for it ("release-date")
        if !p.near[LOOK].is_empty() && SAYS.is_match(under) {
            add(false, same(only(&[LOOK, NTH])));
        }
        let mut all = p.near.clone();
        if !self.asked(&all[GROUP]) {
            all[GROUP] = ANY.into();
        }
        add(false, same(all));
        out
    }

    /// A place must lead back to the fact, here and now. Otherwise it is no use tomorrow.
    fn leads(&self, p: &Place, want: &str) -> bool {
        let r = self.read(p);
        r.sure && low(&r.text) == low(want)
    }

    // ---------------------------------------------------------------- reading

    /// Compiles a pattern, or takes the one from before.
    fn test(&self, pattern: String) -> Option<Rc<Fancy>> {
        let make = |p: &String| js::try_fancy(p, "iu").map(Rc::new);
        self.tests.borrow_mut().entry(pattern).or_insert_with_key(make).clone()
    }

    /// Reads what stands at one place today.
    fn read(&self, p: &Place) -> Read {
        static AGAIN: &str = r"^(?-i:[^\p{L}\p{N}]){1,6}?";
        let strict = p.shape != "text";
        // A quick look first: the longest word that has to stand there.
        let around = without_signs(&format!("{} {}", p.before, p.after));
        let must = pieces(&around).into_iter().fold("", |a, w| if len(w) > len(a) { w } else { a });
        let must = js::trim(&must.to_lowercase()).to_string();
        let mut hits: Vec<(String, Option<u32>)> = Vec::new();
        let mut there = false;
        let mut tests = None;
        for (u, l) in self.lines.iter().enumerate() {
            if l.text.is_empty() || !self.low[u].contains(&must) || (strict && !has_digit(&l.text)) {
                continue;
            }
            if near(p, UNDER) != ANY && near(p, UNDER) != self.under(self.o.info[l.at].section) {
                continue;
            }
            let (test, twice) = tests.get_or_insert_with(|| {
                let what = looks_like(&p.shape);
                let (from, to) = (if p.cut_left { "" } else { "^" }, if p.cut_right { "" } else { "$" });
                let test = self.test(format!("{from}{}({what}){}{to}", self.pattern(&p.before), self.pattern(&p.after)));
                // "Price: £60 £45": which of the two is it?
                let twice = strict && p.cut_right && p.after.is_empty();
                (test, twice.then(|| self.test(format!("{AGAIN}({what})"))).flatten())
            });
            let Some(test) = test else { break };
            for m in test.captures_iter(&l.text) {
                let Some((all, value)) = m.ok().and_then(|m| Some((m.get(0)?, m.get(1)?))) else { break };
                let text = js::trim(value.as_str());
                if self.shape(text) != p.shape || !text.chars().any(is_wordy) || NOTHING.is_match(text) || len(text) > 400 {
                    continue;
                }
                let now = &self.around(u).near;
                // It was the only one with this label. Is there another one today?
                let here = p.near.iter().zip(now).all(|(t, n)| t == ANY || t == n);
                if !here && !(p.only && [OWN, HEAD, ROW, PREV].iter().all(|i| near(p, *i) == now[*i])) {
                    break;
                }
                there |= here;
                hits.push((text.to_string(), self.number(l, p, all.start(), all.as_str(), value.as_str())));
                let more = twice.as_ref().and_then(|t| t.captures(&l.text[all.end()..]).ok()?);
                hits.extend(more.and_then(|m| Some((m.get(1)?.as_str().to_string(), None))));
            }
        }
        let Some((text, i)) = hits.first().filter(|first| there && hits.iter().all(|h| low(&h.0) == low(&first.0))) else {
            return Read { there, ..Read::default() };
        };
        Read { there, sure: true, text: text.clone(), i: *i }
    }

    /// The number of the element in which the value begins
    fn number(&self, l: &Line, p: &Place, start: usize, all: &str, value: &str) -> Option<u32> {
        let skip = if p.before.is_empty() { 0 } else { all.chars().next().map_or(0, char::len_utf8) };
        let from = all[skip..].find(value).map_or(start.checked_sub(1), |k| Some(start + skip + k));
        let node = from.and_then(|from| l.parts.iter().rfind(|(begin, _)| *begin <= from)).map_or(l.at, |x| x.1);
        Some(self.o.nodes[node].i).filter(|i| *i > 0)
    }
}

fn same(a: &str, b: &str) -> bool {
    a == b || close(a, b) > 0.8 || related(a, b)
}

/// Without the name that the page has for it, because that is no text
fn said_around(p: &Place) -> String {
    let near = p.near.iter().enumerate().filter(|(i, _)| *i != LOOK).map(|(_, x)| x.as_str());
    [p.before.as_str(), &p.after].into_iter().chain(near).collect::<Vec<_>>().join(" ")
}

type Parts = Vec<(bool, String)>;

/// Cuts texts into pieces: what `find` finds (from, to) is a sign from then on, or is replaced by one.
fn split(parts: Parts, find: impl Fn(&str) -> Vec<(usize, usize, Option<&'static str>)>) -> Parts {
    let mut out = Vec::new();
    for (is_sign, t) in parts {
        let mut done = 0;
        if !is_sign {
            for (from, to, sign) in find(&t) {
                out.push((false, t[done..from].to_string()));
                out.push((true, sign.unwrap_or(&t[from..to]).to_string()));
                done = to;
            }
        }
        out.push((is_sign, if done == 0 { t } else { t[done..].to_string() }));
    }
    out
}

/// A quick look before the slow pattern: a day has a number, or one of these words.
fn may_name_a_day(t: &str) -> bool {
    static WORD: Pattern = LazyLock::new(|| js::re("ago|last|day|just now", "iu"));
    has_digit(t) || WORD.is_match(t)
}

fn is_letter(c: char) -> bool {
    if c.is_ascii() { c.is_ascii_alphabetic() } else { LETTER.is_match(c.encode_utf8(&mut [0; 4])) }
}

/// How often letters and numbers follow each other: "a#a#" is a code.
fn changes(x: &str) -> usize {
    static CHANGE: Pattern = LazyLock::new(|| js::re("a#|#a", ""));
    CHANGE.find_iter(x).count()
}

/// The page's own name for something without its numbers: "price-12" is "price-0".
fn zeros(x: &str) -> String {
    static DIGITS: Pattern = LazyLock::new(|| js::re(r"\d+", ""));
    DIGITS.replace_all(x, "0").into_owned()
}

/// What to look for between the words around the answer
fn looks_like(shape: &str) -> String {
    let inner = match shape {
        "text" => return ".+?".into(),
        "date" => DATE.clone(),
        "version" => VERSION.into(),
        "code" => r"\S+".into(),
        _ => {
            let mut out = String::new();
            for c in shape.chars() {
                match c {
                    '#' => out += NUMBER,
                    'a' => out += r"(?-i:\p{L})+",
                    ' ' => out += r"\s+",
                    c => out += &escaped(c.encode_utf8(&mut [0; 4])),
                }
            }
            out
        }
    };
    format!(r"(?<!(?-i:[\p{{L}}\p{{N}}])|\d[.,:]){inner}(?!(?-i:[\p{{L}}\p{{N}}])|[.,:]\d)")
}

/// Words, signs of a pattern, spaces, and everything else one by one
fn pieces(t: &str) -> Vec<&str> {
    static PIECES: Pattern = LazyLock::new(|| js::re(r"\{[\w#@%]+\}|[\p{L}\p{N}]+|\s+|[^\p{L}\p{N}\s]", "u"));
    PIECES.find_iter(t).map(|m| m.as_str()).collect()
}

// ------------------------------------------------------------------ two pages

/// What two texts have in common at their end, or at their beginning, and whether that is all of them
fn common(a: &str, b: &str, end: bool) -> (String, bool) {
    let (mut x, mut y) = (pieces(a), pieces(b));
    if end {
        x.reverse();
        y.reverse();
    }
    let k = x.iter().zip(&y).take_while(|(a, b)| a == b).count();
    let all = k == x.len() && k == y.len();
    x.truncate(k);
    if end {
        x.reverse();
    }
    let text = x.concat();
    (if js::trim(&text).is_empty() { String::new() } else { text }, all)
}

/// The same place on two pages, with other things around it: what differs says nothing.
/// "requests 2.34.2" stands above "Python HTTP for Humans", "flask 3.1.2" above something else.
fn general(a: &Place, b: &Place) -> Option<Place> {
    if a.shape != b.shape || a.near.len() != b.near.len() || a.near.len() <= UNDER {
        return None;
    }
    let differ: Vec<usize> = (0..a.near.len()).filter(|i| a.near[*i] != b.near[*i] && a.near[*i] != ANY && b.near[*i] != ANY).collect();
    // Two neighbours may differ if the page itself has a name for this place.
    let most = if near(a, LOOK).is_empty() || near(a, LOOK) == ANY { 1 } else { 2 };
    if differ.contains(&MORE) || differ.contains(&LOOK) || differ.len() > most {
        return None;
    }
    let near: Vec<String> = a.near.iter().zip(&b.near).map(|(x, y)| if x == y { x.clone() } else { ANY.into() }).collect();
    let (before, all_left) = common(&a.before, &b.before, true);
    let (after, all_right) = common(&a.after, &b.after, false);
    let cut_left = !all_left || a.cut_left || b.cut_left;
    let cut_right = !all_right || a.cut_right || b.cut_right;
    // A text has to begin and end somewhere.
    if a.shape == "text" && ((cut_left && before.is_empty()) || (cut_right && after.is_empty())) {
        return None;
    }
    if !SAYS.is_match(&format!("{} {before} {after}", near.join(" "))) {
        return None;
    }
    let only = a.only && b.only && near[PREV] != ANY;
    Some(Place { before, after, cut_left, cut_right, shape: a.shape.clone(), near, only })
}

// ------------------------------------------------------------------ learning

/// Is this text so special that it can hardly stand on the page by chance?
fn special(s: &str) -> bool {
    static YEAR: Pattern = LazyLock::new(|| js::re(r"^(1[89]|20)\d\d$", ""));
    if has_digit(s) { s.bytes().filter(u8::is_ascii_digit).count() >= 4 && !YEAR.is_match(s) } else { words(s).len() >= 3 || len(s) >= 14 }
}

/// Without the signs around a word
fn trim(s: &str) -> &str {
    s.trim_start_matches(|c| js::is_space(c) || "(\"'“”‘’[*_`".contains(c))
        .trim_end_matches(|c| js::is_space(c) || ".,;:!?)\"'“”‘’]*_`".contains(c))
}

fn slice(s: &str, from: usize, to: usize) -> &str {
    s.get(from..to).unwrap_or("")
}

/// Finds the pieces of one answer on the page and collects them.
struct Finder<'a> {
    c: Context<'a>,
    /// all lines in small letters
    all: String,
    facts: Vec<Found>,
}

/// A piece of the answer: its number and the text as it stands in the answer
type Hit = Option<(usize, String)>;

impl Finder<'_> {
    fn locate(&mut self, text: &str) -> Hit {
        let text = flat(text);
        let short = trim(&text);
        for t in [Some(text.as_str()), (short != text).then_some(short)].into_iter().flatten() {
            if t.is_empty() || len(t) > 300 || !self.all.contains(&t.to_lowercase()) {
                continue;
            }
            // The package "curl" has the licence "curl", but the next one is not licensed under its own name.
            if self.c.list.iter().any(|(k, _)| low(&self.c.inputs[*k]) == low(t)) {
                return None;
            }
            // "Which is older, A or B?" That is a choice, not something that stands on the page.
            let k = keys(t);
            if !k.is_empty() && k.iter().all(|w| self.c.goal_keys.contains(w)) {
                return None;
            }
            if let Some(known) = self.facts.iter().position(|f| f.was == t) {
                return Some((known + 1, t.to_string()));
            }
            let places = self.c.places_of(t);
            if places.is_empty() {
                continue;
            }
            let sure = special(t) || places.iter().any(|p| self.c.fits(p, t) > 0);
            self.facts.push(Found { was: t.to_string(), sure, places });
            return Some((self.facts.len(), t.to_string()));
        }
        None
    }

    /// Words of the question at the beginning and at the end of an answer, and what is between them
    fn edges<'t>(&self, answer: &'t str) -> [&'t str; 3] {
        let is_asked = |t: &str| {
            let k = keys(t);
            let about = |w: &String| self.c.ask.iter().any(|q| same(w, q));
            !has_digit(t) && letters_in_a_row(t) && !k.is_empty() && k.iter().all(about)
        };
        let words: Vec<(usize, &str)> = answer.split(' ').map(|w| (w.as_ptr() as usize - answer.as_ptr() as usize, w)).collect();
        let (mut from, mut to) = (0, words.len());
        while from + 1 < to && is_asked(words[from].1) {
            from += 1;
        }
        while to > from + 1 && is_asked(words[to - 1].1) {
            to -= 1;
        }
        let end = words[to - 1].0 + words[to - 1].1.len();
        [&answer[..words[from].0], &answer[words[from].0..end], &answer[end..]]
    }

    /// The answer with its facts taken out: "Born on {1} in {2}". Nothing if a word of it cannot be explained.
    fn template(&mut self, answer: &str) -> Option<String> {
        static TITLE: Pattern = LazyLock::new(|| js::re(r"\p{L}{2,}:$", "u"));
        if answer.is_empty() || len(answer) > 600 {
            return None;
        }
        // "MIT license" is "MIT" next to a word of the question. The next one may be "Apache-2.0 license".
        let [lead, core, trail] = self.edges(answer);
        if let Some((n, t)) = self.locate(core) {
            return Some(format!("{lead}{}{trail}", core.replacen(&t, &format!("{{{n}}}"), 1)));
        }
        if core != answer
            && let Some((n, t)) = self.locate(answer)
        {
            return Some(answer.replacen(&t, &format!("{{{n}}}"), 1));
        }
        let mut ask = self.c.goal_keys.clone();
        ask.extend(self.c.inputs.values().flat_map(|v| keys(v)));
        let said = |t: &str| {
            let k = keys(t);
            let known = |w: &String| ask.contains(w) || (!has_digit(w) && ask.iter().any(|q| close(q, w) > 0.8));
            if k.is_empty() { PLAIN.is_match(t) || !t.chars().any(is_wordy) } else { k.iter().all(known) }
        };
        let mut tokens: Vec<(usize, usize, &str)> = Vec::new();
        for w in answer.split(' ').take(60) {
            let from = w.as_ptr() as usize - answer.as_ptr() as usize;
            tokens.push((from, from + w.len(), if trim(w).is_empty() { w } else { trim(w) }));
        }
        let mut spans: Vec<(usize, usize, usize)> = Vec::new();
        let mut left: Vec<&str> = Vec::new();
        let mut i = 0;
        while i < tokens.len() {
            let (from, to, t) = tokens[i];
            if said(t) {
                i += 1;
                continue;
            }
            // The longest piece that stands on the page in one place
            let mut hit = None;
            if !TITLE.is_match(&answer[from..to]) {
                for j in (i..tokens.len().min(i + 30)).rev().filter(|j| !PLAIN.is_match(tokens[*j].2)) {
                    hit = self.locate(&answer[from..tokens[j].1]).map(|(n, t)| (j, n, t));
                    if hit.is_some() {
                        break;
                    }
                }
            }
            let Some((j, n, t)) = hit else {
                left.push(t);
                i += 1;
                continue;
            };
            let at = from + answer[from..].find(&t).unwrap_or(0);
            spans.push((at, at + t.len(), n));
            i = j + 1;
        }
        // "Ann, Ben and Cem": the next page may have four of them, or two.
        if spans.is_empty() || spans.windows(2).any(|s| JOINS.is_match(slice(answer, s[0].1, s[1].0))) {
            return None;
        }
        let labels = keys(&self.facts.iter().flat_map(|f| f.places.iter().map(said_around)).collect::<Vec<_>>().join(" "));
        let explained = |t: &&str| {
            let k = keys(t);
            !has_digit(t) && !k.is_empty() && k.iter().all(|w| labels.iter().any(|l| same(l, w)))
        };
        if !left.iter().all(explained) {
            return None;
        }
        let mut say = String::new();
        let mut end = 0;
        for (from, to, n) in &spans {
            say += &format!("{}{{{n}}}", self.c.slot(slice(answer, end, *from)));
            end = *to;
        }
        say += &self.c.slot(&answer[end..]);
        // "Moby-Dick" instead of "Moby Dick" would stay in the sentence when somebody asks about Dracula.
        let rest = keys(&without_signs(&say));
        let stays = |w: &String| !self.c.goal_keys.contains(w) && rest.iter().any(|r| r == w || close(r, w) > 0.7);
        if self.c.inputs.values().any(|v| keys(v).iter().any(stays)) {
            return (spans.len() == 1).then(|| format!("{{{}}}", spans[0].2));
        }
        Some(say)
    }

    /// The same form with every value replaced by where it stands on the page. Nothing if only an AI can fill it in.
    fn form(&mut self, x: &Value, path: &mut Vec<String>) -> Option<Value> {
        let Value::Object(fields) = x else { return self.leaf(x, path) };
        let mut all = Map::new();
        for (k, v) in fields {
            path.push(k.clone());
            let made = self.form(v, path);
            path.pop();
            all.insert(k.clone(), made?);
        }
        Some(json!({ "all": all }))
    }

    /// One value of the form: a text of the page, a number of the page, or an input of the task
    fn leaf(&mut self, v: &Value, path: &[String]) -> Option<Value> {
        // The name of the field belongs to the question: { "price": 12.5 }.
        let was = self.c.ask.clone();
        self.c.ask = unique([was.clone(), code_keys(&path.join(" "))].concat());
        let made = self.value(v);
        self.c.ask = was;
        made
    }

    fn value(&mut self, v: &Value) -> Option<Value> {
        static SPELLED: Pattern = LazyLock::new(|| js::re(r"[-−]?\d+(?:[.,]\d+)*", ""));
        if let Some(v) = v.as_str() {
            let own = self.c.list.iter().find(|(k, _)| low(&self.c.inputs[*k]) == low(v)).map(|(k, _)| k.to_string());
            let name = own.or_else(|| Some(self.locate(v)?.0.to_string()))?;
            return Some(json!({ "text": format!("{{{name}}}") }));
        }
        let v = v.as_f64()?;
        let all = self.c.lines.iter().flat_map(|l| SPELLED.find_iter(&l.text)).map(|m| m.as_str());
        let spelled = unique(all.filter(|t| number(t, false) == v).map(str::to_string).collect());
        let n = spelled.iter().take(4).find_map(|t| self.locate(t))?.0;
        Some(json!({ "number": format!("{{{n}}}") }))
    }
}

fn letters_in_a_row(t: &str) -> bool {
    static TWO: Pattern = LazyLock::new(|| js::re(r"\p{L}{2}", "u"));
    TWO.is_match(t)
}

/// Remembers where the pieces of an answer stood on the page. Nothing if a piece of the answer does not stand there.
pub fn remember(snap: &Snap, answer: &str, q: Asked) -> Option<Spot> {
    static LATEST: Pattern = LazyLock::new(|| js::re(r"\b(latest|newest)\b", "i"));
    let none = IndexMap::new();
    let o = outline(snap);
    let c = Context::new(&o, q.goal, q.inputs.unwrap_or(&none));
    // The cheapest, the most: nobody knows today which one that is tomorrow. The latest version is fine, if it does not stand in a list.
    if most(&LATEST.replace_all(&c.goal, "")) {
        return None;
    }
    let mut f = Finder { all: c.low.join("\n"), c, facts: Vec::new() };
    let now = f.template(&flat(answer)).map(|say| {
        let form = q.data.and_then(|data| f.form(data, &mut Vec::new()));
        let tag = form.is_some().then(|| q.tag.to_string());
        Spot { say, form, tag, facts: std::mem::take(&mut f.facts) }
    });
    match q.old {
        Some(old) => f.c.merge(old, now, answer),
        None => now,
    }
}

impl Context<'_> {
    /// Puts together what is known from before and what was seen today. A place that misled is dropped.
    fn merge(&self, old: &Spot, now: Option<Spot>, answer: &str) -> Option<Spot> {
        let today = |f: &Found| f.places.iter().map(|p| (p.clone(), self.read(p))).collect::<Vec<_>>();
        let Some(mut now) = now else {
            // Today's answer could not be placed. What was known stays, unless it says something else.
            let said = low(answer);
            let wrong = |(_, r): &(Place, Read)| r.there && !(r.sure && said.contains(&low(&r.text)));
            let misled = old.facts.iter().any(|f| today(f).iter().any(wrong));
            return (!misled).then(|| old.clone());
        };
        if now.facts.len() != old.facts.len() {
            return Some(now);
        }
        for (f, was) in now.facts.iter_mut().zip(&old.facts) {
            let before = today(was);
            let right = |r: &Read| r.sure && low(&r.text) == low(&f.was);
            // The AI and the place said the same new thing: from now on the place alone is enough.
            let agree = before.iter().any(|(_, r)| right(r)) && (was.sure || low(&f.was) != low(&was.was));
            let wider = f.places.iter().flat_map(|p| was.places.iter().filter_map(|q| general(q, p)));
            let mut places: Vec<Place> = wider.filter(|p| self.leads(p, &f.was)).collect();
            places.extend(f.places.iter().cloned());
            places.extend(before.iter().filter(|(_, r)| !r.there || right(r)).map(|(p, _)| p.clone()));
            f.sure |= agree;
            f.places = Vec::new();
            for p in places {
                if f.places.len() < 6 && !f.places.contains(&p) {
                    f.places.push(p);
                }
            }
        }
        Some(now)
    }
}

// ------------------------------------------------------------------ reading again

/// Reads the answer where it stood last time.
pub fn reread(snap: &Snap, at: &Spot, goal: &str, inputs: &IndexMap<String, String>) -> Reread {
    let o = outline(snap);
    let c = Context::new(&o, goal, inputs);
    let got: Vec<(bool, String, Option<&Place>, Option<u32>)> = at
        .facts
        .iter()
        .map(|f| {
            let mut l = f.places.iter().map(|p| (p, c.read(p))).filter(|(_, r)| r.there);
            let Some((p, first)) = l.next() else { return (false, String::new(), f.places.first(), None) };
            let sure = f.sure && first.sure && l.all(|(_, r)| r.sure && low(&r.text) == low(&first.text));
            (sure, first.text, Some(p), first.i)
        })
        .collect();
    let value = |k: &str| match k.parse::<usize>() {
        Ok(n) if n > 0 && n <= got.len() && n.to_string() == k => Some(got[n - 1].1.clone()),
        _ => inputs.get(k).cloned(),
    };
    let fill = |t: &str| SLOT.replace_all(t, |m: &Captures| value(&m[1]).unwrap_or_else(|| m[0].to_string())).into_owned();
    let sure = !got.is_empty() && got.iter().all(|g| g.0);
    let places = || got.iter().filter_map(|g| g.2);
    let labels = places().flat_map(|p| {
        let names = [PREV, ROW, HEAD, GROUP, OWN].map(|i| near(p, i)).into_iter().filter(|x| LETTER.is_match(&without_signs(x)));
        let all: Vec<String> = [fill(near(p, UNDER))].into_iter().chain(names.map(str::to_string)).collect();
        all.into_iter().map(|t| js::trim(&without_signs(&t)).to_string())
    });
    Reread {
        sure,
        answer: if sure { fill(&at.say) } else { String::new() },
        i: got.first().and_then(|g| g.3),
        data: at.form.as_ref().filter(|_| sure).map(|form| fill_form(form, &fill)),
        words: unique(labels.collect()).into_iter().filter(|t| t != ANY).collect::<Vec<_>>().join(" "),
        place: unique(places().map(in_words).filter(|x| !x.is_empty()).collect()).join(" and "),
    }
}

/// under "Blue mug", next to "Price"
fn in_words(p: &Place) -> String {
    static NAMELESS: Pattern = LazyLock::new(|| js::re(r"\{[#@%]\}", ""));
    let plain = |t: &str| NAMELESS.replace_all(t, "…").into_owned();
    let before = without_signs(&p.before);
    let next = [near(p, PREV), &before, near(p, ROW), near(p, HEAD), near(p, OWN)];
    let next = next.into_iter().find(|x| letters_in_a_row(&without_signs(x)));
    let mut out = Vec::new();
    if LETTER.is_match(&without_signs(near(p, UNDER))) {
        out.push(format!("under \"{}\"", cut(&plain(near(p, UNDER)), 50)));
    }
    out.extend(next.map(|x| format!("next to \"{}\"", cut(js::trim(&plain(x)), 50))));
    out.join(", ")
}

fn fill_form(x: &Value, fill: &impl Fn(&str) -> String) -> Value {
    if let Some(all) = x["all"].as_object() {
        return all.iter().map(|(k, v)| (k.clone(), fill_form(v, fill))).collect();
    }
    match x["number"].as_str() {
        Some(n) => whole_number(number(&fill(n), false)),
        None => Value::String(fill(x["text"].as_str().unwrap_or(""))),
    }
}

/// 7 and not 7.0, as version 1 wrote it
fn whole_number(x: f64) -> Value {
    if x.fract() == 0.0 && x.abs() < 1e15 { json!(x as i64) } else { json!(x) }
}

/// Does every place show this input? Then the answer follows it, even if no step used it.
pub fn shows(at: Option<&Spot>, name: &str) -> bool {
    let slot = format!("{{{name}}}");
    at.is_some_and(|at| !at.facts.is_empty() && at.facts.iter().all(|f| f.places.iter().all(|p| said_around(p).contains(&slot))))
}
