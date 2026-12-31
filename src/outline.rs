//! Puts the flat list from the page back into shape: which section, which row,
//! which part of the page does each control belong to?

use crate::js;
use crate::types::{Kind, Node, Snap};
use std::sync::OnceLock;

/// Where one node stands. The numbers are places in the list of nodes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    /// the row or list item around it
    pub item: Option<usize>,
    /// the list, table or menu around it
    pub list: Option<usize>,
    /// the part of the page, such as the navigation
    pub region: Option<usize>,
    /// lies on top of the page, as a dialog does
    pub top: bool,
    /// the heading above it
    pub section: Option<usize>,
    /// the control it is a part of
    pub inside: Option<usize>,
}

/// A page in shape. It borrows the nodes, and is quick to make again.
#[derive(Debug)]
pub struct Outline<'a> {
    pub nodes: &'a [Node],
    pub kids: Vec<Vec<usize>>,
    pub roots: Vec<usize>,
    pub info: Vec<Info>,
    /// the row each node stands in, worked out by `notes::write` when it is needed
    pub(crate) row: OnceLock<Vec<Option<usize>>>,
}

fn is_region(role: &str) -> bool {
    let parts =
        ["navigation", "main", "complementary", "banner", "contentinfo", "form", "search", "dialog", "alertdialog", "popup", "region"];
    parts.contains(&role)
}

pub fn outline(snap: &Snap) -> Outline<'_> {
    shape(&snap.nodes)
}

/// The same for a list of nodes without a page around it
pub fn shape(nodes: &[Node]) -> Outline<'_> {
    let mut kids = vec![Vec::new(); nodes.len()];
    let mut roots = Vec::new();
    let mut info: Vec<Info> = Vec::with_capacity(nodes.len());
    let mut headings: Vec<usize> = Vec::new();
    for (at, n) in nodes.iter().enumerate() {
        let mut me = Info::default();
        // Parents always stand before their children.
        if let Some(p) = n.parent().filter(|p| *p < at) {
            kids[p].push(at);
            let (up, around) = (&info[p], &nodes[p]);
            let role = if around.k == Kind::Box { around.r.as_str() } else { "" };
            me = Info {
                item: if role == "item" { Some(p) } else { up.item },
                list: if matches!(role, "list" | "table" | "listbox" | "menu") { Some(p) } else { up.list },
                region: if is_region(role) { Some(p) } else { up.region },
                top: up.top || around.top,
                section: None,
                inside: if around.k == Kind::Control { Some(p) } else { up.inside },
            };
        } else {
            roots.push(at);
        }
        me.top |= n.top;
        // The heading that counts is the last one that is not shut away in some other row.
        headings.retain(|h| info[*h].item.is_none_or(|item| is_inside(nodes, at, item)));
        me.section = headings.last().copied();
        if n.k == Kind::Heading {
            headings.retain(|h| nodes[*h].l < n.l);
            headings.push(at);
        }
        info.push(me);
    }
    Outline { nodes, kids, roots, info, row: OnceLock::new() }
}

/// Is `at` the node `around`, or somewhere below it?
pub fn is_inside(nodes: &[Node], at: usize, around: usize) -> bool {
    std::iter::successors(Some(at), |p| nodes[*p].parent()).any(|p| p == around)
}

/// All texts and names below a node, in reading order. Version 1 took 400 signs when nothing was said about `max`.
pub fn text_below(o: &Outline, at: usize, max: usize) -> String {
    let mut s = String::new();
    let mut size = 0;
    let mut open: Vec<usize> = o.kids[at].iter().rev().copied().collect();
    while let Some(i) = open.pop().filter(|_| size <= max) {
        let n = &o.nodes[i];
        let from = s.len();
        s.push(' ');
        s.push_str(n.said());
        if !n.v.is_empty() {
            s.push(' ');
            s.push_str(&n.v);
        }
        size += js::len(&s[from..]);
        if n.k != Kind::Control {
            open.extend(o.kids[i].iter().rev());
        }
    }
    js::slice(js::trim(&s), 0, max).to_string()
}

/// One line of the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub at: usize,
    pub text: String,
    /// where each piece begins (the byte in `text`), and its node
    pub parts: Vec<(usize, usize)>,
}

/// Is this a mark that leads to a footnote, such as [4] or [note 1]?
fn is_footnote(text: &str) -> bool {
    let mark = text.strip_prefix('[').and_then(|t| t.strip_suffix(']'));
    mark.is_some_and(|t| !t.contains(']') && (1..=16).contains(&js::len(t)))
}

/// Does this stand in the middle of a line, as a text or a link does?
fn flows(n: &Node, text: &str) -> bool {
    match n.k {
        Kind::Text => !text.starts_with("image: ") && !text.starts_with("image text: "),
        Kind::Control => (n.r == "link" || n.r == "clickable") && n.v.is_empty(),
        _ => false,
    }
}

/// The page line by line. A line with links in it comes from the page in pieces ("MIT", " or ", "Apache-2.0"),
/// here it is whole again. Buttons and fields always stand for themselves.
pub fn lines(o: &Outline) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    // Can the last line go on, and what stands between it and the next piece?
    let mut open = false;
    let mut gap = String::new();
    let end = |out: &mut Vec<Line>, open: &mut bool, gap: &mut String| {
        if let Some(line) = out.last_mut().filter(|_| *open) {
            line.text.push_str(js::trim_end(gap));
        }
        *open = false;
        gap.clear();
    };
    for (at, n) in o.nodes.iter().enumerate() {
        if n.k == Kind::Box {
            end(&mut out, &mut open, &mut gap);
            continue;
        }
        if o.info[at].inside.is_some() {
            continue;
        }
        let text = js::spaced(match n.k {
            Kind::Control if !n.v.is_empty() => &n.v,
            _ => n.said(),
        });
        match &n.j {
            Some(between) => gap = single_spaces(&(gap + between)),
            None => end(&mut out, &mut open, &mut gap),
        }
        let flows = flows(n, &text);
        match out.last_mut().filter(|_| open && flows) {
            Some(_) if is_footnote(&text) => {}
            Some(line) => {
                line.text.push_str(&gap);
                gap.clear();
                line.parts.push((line.text.len(), at));
                line.text.push_str(&text);
            }
            None => {
                end(&mut out, &mut open, &mut gap);
                out.push(Line { at, text, parts: vec![(0, at)] });
                open = flows;
            }
        }
        if flows {
            gap.push_str(n.e.as_deref().unwrap_or(""));
        }
    }
    end(&mut out, &mut open, &mut gap);
    out
}

fn single_spaces(s: &str) -> String {
    let mut was = false;
    s.chars().filter(|c| !(std::mem::replace(&mut was, *c == ' ') && *c == ' ')).collect()
}
