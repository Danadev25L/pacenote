//! What the parts of Pacenote hand to each other.

use serde::{Deserialize, Deserializer, Serialize};

/// The four kinds of things on a page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Control,
    #[default]
    Text,
    Heading,
    Box,
}

fn none(s: &str) -> bool {
    s.is_empty()
}
fn zero(n: &u32) -> bool {
    *n == 0
}
fn no(b: &bool) -> bool {
    !*b
}

// A website can give any number, such as `aria-level="1.5"` or a box that is a billion wide. No number may stop us from reading the page.
fn level<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<u32, D::Error> {
    Ok(f64::deserialize(d)? as u32)
}
fn far<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<i32>, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.map(|y| y as i32))
}
fn area<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<[i32; 4]>, D::Error> {
    Ok(Option::<[Option<f64>; 4]>::deserialize(d)?.map(|b| b.map(|n| n.unwrap_or(0.0) as i32)))
}

/// One thing on the page, as `js/inpage.js` hands it out. The names are short, because thousands of them come over the wire.
/// An empty text means the same as a field that is not there.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Node {
    pub k: Kind,
    /// where the parent stands in the list, -1 if there is none
    pub p: i32,
    /// the number of the element, 0 if it has none. Texts and headings count from a million on
    #[serde(skip_serializing_if = "zero")]
    pub i: u32,
    /// role
    #[serde(skip_serializing_if = "none")]
    pub r: String,
    /// name
    #[serde(skip_serializing_if = "none")]
    pub n: String,
    /// text
    #[serde(skip_serializing_if = "none")]
    pub t: String,
    /// value
    #[serde(skip_serializing_if = "none")]
    pub v: String,
    /// states, such as checked, open, disabled
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub s: Vec<String>,
    /// options of a list
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub o: Vec<String>,
    /// address of a link
    #[serde(skip_serializing_if = "none")]
    pub u: String,
    /// hints from the source code: classes, ids
    #[serde(skip_serializing_if = "none")]
    pub x: String,
    /// placeholder
    #[serde(skip_serializing_if = "none")]
    pub ph: String,
    /// description
    #[serde(skip_serializing_if = "none")]
    pub d: String,
    /// what a control without a name is probably for
    #[serde(skip_serializing_if = "none")]
    pub guess: String,
    /// opens a menu, a list or a dialog
    #[serde(skip_serializing_if = "none")]
    pub pop: String,
    /// a button that sends the form it stands in
    #[serde(skip_serializing_if = "no")]
    pub sub: bool,
    /// the element that has to be pointed at first
    #[serde(skip_serializing_if = "zero")]
    pub hov: u32,
    /// level of a heading
    #[serde(skip_serializing_if = "zero", deserialize_with = "level")]
    pub l: u32,
    /// x, y, width, height
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "area")]
    pub b: Option<[i32; 4]>,
    /// how far down
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "far")]
    pub y: Option<i32>,
    /// is it on the part of the page that can be seen?
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// number of the table column
    #[serde(skip_serializing_if = "Option::is_none")]
    pub c: Option<i32>,
    /// stands in the head of a table
    #[serde(skip_serializing_if = "Option::is_none")]
    pub th: Option<u32>,
    /// what stood between the piece before and this one, if both belong to the same line
    #[serde(skip_serializing_if = "Option::is_none")]
    pub j: Option<String>,
    /// what follows after it in the same line
    #[serde(skip_serializing_if = "Option::is_none")]
    pub e: Option<String>,
    /// lies on top of everything else
    #[serde(skip_serializing_if = "no")]
    pub top: bool,
    /// plain reader only: cannot be reached
    #[serde(skip_serializing_if = "no")]
    pub off: bool,
    /// plain reader only: one can write in it, but nothing says so
    #[serde(skip_serializing_if = "no")]
    pub bare: bool,
    /// plain reader only: reacts to the mouse, but is not in the snapshot as something of its own
    #[serde(skip_serializing_if = "no")]
    pub flat: bool,
}

impl Node {
    /// Where the parent stands in the list
    pub fn parent(&self) -> Option<usize> {
        usize::try_from(self.p).ok()
    }
    /// What can be read there: the text, or the name of anything else
    pub fn said(&self) -> &str {
        if self.k == Kind::Text { &self.t } else { &self.n }
    }
    /// Is it in this state, such as "checked"?
    pub fn is(&self, state: &str) -> bool {
        self.s.iter().any(|s| s == state)
    }
}

/// The reader lists parents before their children, and everything that walks up a page relies on it. But it runs inside the page,
/// and a website could put a reader of its own in its place. So a parent that cannot be right is taken away.
fn sound<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<Node>, D::Error> {
    let mut nodes = Vec::<Node>::deserialize(from)?;
    for (at, node) in nodes.iter_mut().enumerate() {
        if node.parent().is_some_and(|p| p >= at) {
            node.p = -1;
        }
    }
    Ok(nodes)
}

/// A page as it was read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snap {
    pub url: String,
    pub title: String,
    pub ready: String,
    #[serde(deserialize_with = "sound")]
    pub nodes: Vec<Node>,
    /// canvas and video elements, whose content cannot be read
    pub pictures: u32,
    pub elements: u32,
    /// plain reader only: the page in the form of Playwright's snapshots
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verb {
    Click,
    Doubleclick,
    Hover,
    Type,
    Select,
    Press,
    Scroll,
    Back,
    Forward,
    Reload,
    Wait,
    Open,
    Find,
    Read,
    Drag,
    Upload,
    Done,
    Fail,
    Ask,
    Note,
}

impl Verb {
    /// The word in the language of the AI, such as `click`
    pub fn as_str(self) -> &'static str {
        match self {
            Verb::Click => "click",
            Verb::Doubleclick => "doubleclick",
            Verb::Hover => "hover",
            Verb::Type => "type",
            Verb::Select => "select",
            Verb::Press => "press",
            Verb::Scroll => "scroll",
            Verb::Back => "back",
            Verb::Forward => "forward",
            Verb::Reload => "reload",
            Verb::Wait => "wait",
            Verb::Open => "open",
            Verb::Find => "find",
            Verb::Read => "read",
            Verb::Drag => "drag",
            Verb::Upload => "upload",
            Verb::Done => "done",
            Verb::Fail => "fail",
            Verb::Ask => "ask",
            Verb::Note => "note",
        }
    }
}

/// A thing on the page: its number, or a text to quote
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Target {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub i: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// One command, such as `type 13 Lisbon`
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cmd {
    pub verb: Verb,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub i: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "no")]
    pub enter: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<Target>,
}

impl Cmd {
    pub fn new(verb: Verb) -> Self {
        Cmd { verb, i: None, text: None, value: None, enter: false, to: None }
    }
}

/// Where the browser is right now
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Where {
    pub url: String,
    pub title: String,
    pub status: Option<u16>,
    /// the check for robots that the site shows, if any
    pub wall: String,
}

/// What an AI has used
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Spent {
    pub calls: u32,
    #[serde(rename = "in")]
    pub input: u64,
    #[serde(rename = "out")]
    pub output: u64,
    /// US dollars
    pub cost: f64,
}

/// Every error is a sentence for a person. `last` means that trying again would not help.
#[derive(Clone, Debug)]
pub struct Error {
    pub text: String,
    pub last: bool,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
    pub fn new(text: impl Into<String>) -> Self {
        Error { text: text.into(), last: false }
    }
    pub fn last(text: impl Into<String>) -> Self {
        Error { text: text.into(), last: true }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

impl std::error::Error for Error {}

macro_rules! from {
    ($($t:ty),*) => { $(impl From<$t> for Error { fn from(e: $t) -> Self { Error::new(e.to_string()) } })* };
}
from!(std::io::Error, serde_json::Error, url::ParseError);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_lies_about_its_parts_does_no_harm() {
        let page = r#"{"nodes": [{"k": "text", "p": 7, "t": "a"}, {"k": "text", "p": 1, "t": "b"}, {"k": "text", "p": 0, "t": "c"}]}"#;
        let snap: Snap = serde_json::from_str(page).expect("a page");
        assert_eq!(snap.nodes.iter().map(|n| n.p).collect::<Vec<_>>(), [-1, -1, 0]);
        assert_eq!(crate::notes::notes(&snap, &Default::default()).text, "a · b · c");
    }
}
