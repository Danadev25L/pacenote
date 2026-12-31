//! The pace notes: what the AI gets to see of a page.
//!
//! A small page is shown whole. Of a big page only the part that fits a token budget is
//! shown: the controls most likely to be needed next, each with the heading and the row it
//! belongs to, plus a short list of what was left out.

use crate::js::{self, cut};
use crate::model::MODEL;
use crate::outline::{Outline, outline};
pub use crate::rank::{Ask, Past};
use crate::rank::{Fact, Row, chances, facts, sign};
use crate::types::{Kind, Node, Snap};
use crate::words::{keys, tokens};
use regex::Regex;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

/// How many tokens the notes of one page may cost.
pub const BUDGET: f64 = 1000.0;

/// The notes for one page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notes {
    pub text: String,
    /// is this the whole page?
    pub whole: bool,
    /// the numbers of everything in the notes
    pub shown: Vec<u32>,
    pub tokens: usize,
    /// all controls of the page
    pub controls: usize,
    /// the controls among `shown`
    pub seen: usize,
    /// the parts of the page of which nothing is shown
    pub left: String,
    /// how likely each number is the one needed next, empty if the page is shown whole
    pub chance: HashMap<u32, f64>,
}

/// What a control is called in the notes. Links and the like need no word.
fn word(role: &str) -> Option<&'static str> {
    Some(match role {
        "textbox" => "field",
        "searchbox" => "search field",
        "password" => "password field",
        "spinbutton" => "number field",
        "combobox" | "listbox" => "select",
        "menuitem" | "link" | "clickable" | "treeitem" | "gridcell" => "",
        "menuitemcheckbox" => "checkbox",
        "menuitemradio" => "radio",
        "button" => "button",
        "option" => "option",
        "file" => "file field",
        "date" => "date field",
        "time" => "time field",
        "datetime" => "date-time field",
        "month" => "month field",
        "week" => "week field",
        "color" => "color field",
        _ => return None,
    })
}

/// What a part of the page is called, with its name if it has one
fn part(b: &Node, max: usize) -> String {
    let word = match b.r.as_str() {
        "navigation" => "nav",
        "banner" => "top bar",
        "contentinfo" => "footer",
        "complementary" => "side",
        "dialog" | "alertdialog" => "DIALOG",
        "popup" => "POPUP",
        "region" => "part",
        role => role,
    };
    if b.n.is_empty() { word.to_string() } else { format!("{word} {}", cut(&b.n, max)) }
}

/// One control in as few words as possible: `[12] button Buy (disabled)`. Version 1 took `max` 70 when nothing was said.
/// `goal` are the `keys` of the task, to choose among many options.
pub fn line(n: &Node, max: usize, goal: Option<&HashSet<String>>) -> String {
    match n.k {
        Kind::Text => return n.t.clone(),
        Kind::Heading => return format!("# {}", n.n),
        _ => {}
    }
    let mut s = format!("[{}]", n.i);
    for part in [word(&n.r).unwrap_or(&n.r), &name(n, max)] {
        if !part.is_empty() {
            s.push(' ');
            s.push_str(part);
        }
    }
    if !n.ph.is_empty() && n.ph != n.n {
        s += &format!(" \"{}\"", cut(&n.ph, 40));
    }
    if !n.v.is_empty() && n.v != n.n {
        s += &format!(" = {}", cut(&n.v, 60));
    }
    s += &options(n, goal);
    let quiet = ["not checked", "focused", "off", "current"];
    let mut state: Vec<&str> = n.s.iter().map(String::as_str).filter(|x| !quiet.contains(x)).collect();
    if n.hov > 0 {
        state.push("shows on hover");
    }
    if !state.is_empty() {
        s += &format!(" ({})", state.join(", "));
    }
    if !n.d.is_empty() {
        s += &format!(" – {}", cut(&n.d, 60));
    }
    s
}

/// The name of a control, or the best there is instead of one
fn name(n: &Node, max: usize) -> String {
    if !n.n.is_empty() && (n.guess.is_empty() || js::len(&n.n) >= 4) {
        cut(&n.n, max)
    } else if !n.guess.is_empty() {
        format!("({}?)", n.guess)
    } else if !n.ph.is_empty() {
        String::new()
    } else if !n.u.is_empty() {
        format!("({})", cut(&n.u, 40))
    } else {
        "(no name)".to_string()
    }
}

/// The options of a list. Of many only those that fit to the task, and the first three.
fn options(n: &Node, goal: Option<&HashSet<String>>) -> String {
    let others: Vec<&String> = n.o.iter().filter(|x| !x.is_empty() && **x != n.v).collect();
    let mut few = others.clone();
    if others.len() > 8 {
        let fits = |x: &&&String| goal.is_some_and(|goal| keys(x).iter().any(|w| goal.contains(w)));
        few = others.iter().filter(fits).take(5).chain(&others[..3]).copied().collect();
    }
    if few.is_empty() {
        return String::new();
    }
    let more = if others.len() > few.len() { format!("|… {} options", others.len()) } else { String::new() };
    let mut seen = HashSet::new();
    few.retain(|x| seen.insert(*x));
    let few: Vec<String> = few.into_iter().map(|x| cut(x, 28)).collect();
    format!(" {{{}{more}}}", few.join("|"))
}

/// Rows: list items and table rows with more than one thing in them. A menu of single links has none.
/// Gives for every node the row it stands in.
fn rows_of(o: &Outline) -> Vec<Option<usize>> {
    let is_box = |at: usize| o.nodes[at].k == Kind::Box;
    // Only what stands in boxes all the way up is counted.
    let mut open = vec![false; o.nodes.len()];
    for (at, n) in o.nodes.iter().enumerate() {
        open[at] = is_box(at) && n.parent().is_none_or(|p| open[p]);
    }
    let mut size = vec![0; o.nodes.len()];
    for at in (0..o.nodes.len()).rev().filter(|at| open[*at]) {
        size[at] = o.kids[at].iter().map(|k| if is_box(*k) { size[*k] } else { 1 }).sum();
    }
    let mut row = vec![None; o.nodes.len()];
    for (at, me) in o.info.iter().enumerate() {
        row[at] = me.item.and_then(|i| if size[i] > 1 { Some(i) } else { row[i] });
    }
    row
}

/// The rows of one list: how many there are, and which of them are in the notes
#[derive(Default)]
struct Rows {
    all: usize,
    seen: HashSet<usize>,
}

fn rows_in_lists(o: &Outline, row: &[Option<usize>], keep: &BTreeSet<usize>) -> HashMap<Option<usize>, Rows> {
    let mut lists: HashMap<Option<usize>, Rows> = HashMap::new();
    for (at, n) in o.nodes.iter().enumerate() {
        if n.k == Kind::Box && n.r == "item" && row[at] != Some(at) && o.kids[at].iter().any(|k| row[*k] == Some(at)) {
            lists.entry(o.info[at].list).or_default().all += 1;
        }
    }
    for r in keep.iter().filter_map(|at| row[*at]) {
        if let Some(rows) = lists.get_mut(&o.info[r].list) {
            rows.seen.insert(r);
        }
    }
    lists
}

/// The notes while they are written: the lines, and the one that is still open
#[derive(Default)]
struct Sheet {
    out: Vec<String>,
    cur: String,
}

impl Sheet {
    /// Has the open line only a beginning, such as "nav: " or "- "?
    fn begun(&self) -> bool {
        self.cur.ends_with(": ") || self.cur == "- "
    }
    fn end(&mut self) {
        let line = std::mem::take(&mut self.cur);
        if !line.is_empty() && !line.ends_with(": ") && line != "- " {
            self.out.push(line);
        }
    }
    fn add(&mut self, s: &str) {
        if !self.cur.is_empty() && !self.begun() {
            self.cur.push_str(" · ");
        }
        self.cur.push_str(s);
    }
    fn line(&mut self, s: String) {
        self.end();
        self.out.push(s);
    }
    /// How many rows of this list are left out?
    fn rest(&mut self, rows: Option<&Rows>) {
        if let Some(r) = rows.filter(|r| !r.seen.is_empty() && r.all >= r.seen.len() + 3) {
            self.line(format!("… +{} rows", r.all - r.seen.len()));
        }
    }
}

/// Writes down the chosen nodes in reading order, with just enough around them to make sense.
pub fn write(o: &Outline, keep: &BTreeSet<usize>, whole: bool, goal: Option<&HashSet<String>>) -> String {
    let row = o.row.get_or_init(|| rows_of(o));
    let lists = if whole { HashMap::new() } else { rows_in_lists(o, row, keep) };
    let mut sheet = Sheet::default();
    let mut region = None;
    let (mut section, mut in_row, mut list) = (None, None, None);
    for (at, n) in keep.iter().map(|at| (*at, &o.nodes[*at])).filter(|(_, n)| n.k != Kind::Box) {
        let (me, r) = (&o.info[at], row[at]);
        let l = r.and_then(|r| o.info[r].list);
        if l != list {
            sheet.rest(lists.get(&list));
            list = l;
            if r.is_none() {
                sheet.end();
            }
        }
        if region != Some(me.region) {
            sheet.end();
            region = Some(me.region);
            in_row = None;
            let named = me.region.map(|b| &o.nodes[b]).filter(|b| !b.n.is_empty() || (b.r != "main" && b.r != "region"));
            if let Some(b) = named {
                sheet.add(&format!("{}: ", part(b, 40)));
            }
        }
        if n.k == Kind::Heading {
            sheet.line(line(n, 70, None));
            (section, in_row) = (Some(at), None);
            continue;
        }
        if let Some(s) = me.section.filter(|s| me.section != section && !keep.contains(s)) {
            if sheet.cur.ends_with(": ") {
                let label = js::trim(&sheet.cur).to_string();
                sheet.line(label);
            }
            sheet.line(format!("# {}", cut(&o.nodes[s].n, 60)));
            in_row = None;
        }
        section = me.section;
        if r != in_row {
            if !sheet.cur.ends_with(": ") {
                sheet.end();
            }
            if r.is_some() && sheet.cur.is_empty() {
                sheet.cur.push_str("- ");
            }
            in_row = r;
        }
        // Long texts and fields get a line of their own, so that name, value and options are easy to tell apart.
        let field = n.k != Kind::Text && word(&n.r).is_some_and(|w| w.contains("field") || w.contains("select"));
        if r.is_none() && (field || (whole && n.k == Kind::Text && js::len(&n.t) > 100)) {
            sheet.end();
        }
        sheet.add(&match n.k {
            Kind::Text if whole => n.t.clone(),
            Kind::Text => cut(&n.t, 160),
            _ => line(n, if whole { 160 } else { 70 }, goal),
        });
        if r.is_none() && field {
            sheet.end();
        }
    }
    sheet.rest(lists.get(&list));
    sheet.end();
    sheet.out.join("\n")
}

/// The part of a row that tells which row it is: its title, and a price or date if there is one. `not` is left out.
pub fn row_label(o: &Outline, item: usize, not: Option<usize>) -> Vec<usize> {
    static FACT: LazyLock<Regex> = LazyLock::new(|| js::re(r"[$€£¥]\s?\d|\d[\d.,]*\s?(€|usd|eur|kr)\b", "i"));
    let node = |k: usize| &o.nodes[k];
    let mut picks: Vec<usize> = Vec::new();
    let mut open: Vec<usize> = o.kids[item].iter().rev().copied().collect();
    while let Some(k) = open.pop() {
        if node(k).k != Kind::Box && Some(k) != not {
            picks.push(k);
        }
        if node(k).k != Kind::Control && picks.len() < 14 {
            open.extend(o.kids[k].iter().rev());
        }
    }
    // A button is no title, unless picture and name of the row are two buttons that say the same.
    let twice = |n: &Node| picks.iter().filter(|k| node(**k).r == n.r && node(**k).n == n.n).count() > 1;
    let good = |k: &usize| {
        let n = node(*k);
        js::len(n.said()) > 2 && !n.said().starts_with("image") && (n.r != "button" || twice(n))
    };
    let good: Vec<usize> = picks.iter().copied().filter(good).collect();
    let find = |is: &dyn Fn(&Node) -> bool| good.iter().copied().find(|k| is(node(*k)));
    let first = find(&|n| n.k == Kind::Heading).or_else(|| find(&|n| js::len(n.said()) > 6)).or(good.first().copied());
    let fact = good.iter().copied().find(|k| Some(*k) != first && node(*k).k == Kind::Text && FACT.is_match(&node(*k).t));
    first.into_iter().chain(fact).collect()
}

/// What a node costs in the notes
fn cost(n: &Node, goal: Option<&HashSet<String>>) -> usize {
    if n.k == Kind::Text { tokens(&cut(&n.t, 160)) } else { tokens(&line(n, 70, goal)) }
}

/// What was chosen for the notes, and what it costs
struct Choice<'a> {
    o: &'a Outline<'a>,
    goal: &'a HashSet<String>,
    budget: f64,
    spent: f64,
    keep: BTreeSet<usize>,
    /// the same in the order in which it was chosen
    order: Vec<usize>,
    sections: HashSet<usize>,
}

impl Choice<'_> {
    /// Takes a node, together with what tells which row it stands in. Says no if there is no room for it.
    fn add(&mut self, at: usize) -> bool {
        if self.keep.contains(&at) {
            return true;
        }
        let (n, me) = (&self.o.nodes[at], &self.o.info[at]);
        let mut c = cost(n, Some(self.goal)) + 1;
        if let Some(s) = me.section.filter(|s| !self.sections.contains(s)) {
            c += tokens(&self.o.nodes[s].n).min(22) + 3;
        }
        let mut new = vec![at];
        if let Some(item) = me.item.filter(|_| n.k == Kind::Control) {
            new.extend(row_label(self.o, item, Some(at)).into_iter().filter(|k| !self.keep.contains(k)));
            c += new[1..].iter().map(|k| cost(&self.o.nodes[*k], None).min(60) + 1).sum::<usize>();
        }
        if self.spent + c as f64 > self.budget {
            return false;
        }
        self.spent += c as f64;
        self.keep.extend(&new);
        self.order.extend(new);
        self.sections.extend(me.section);
        true
    }
}

/// The notes for one page.
pub fn notes(snap: &Snap, ask: &Ask) -> Notes {
    let budget = ask.budget.unwrap_or(BUDGET);
    let o = outline(snap);
    let goal: HashSet<String> = keys(&format!("{} {}", ask.goal, ask.look)).into_iter().collect();
    let usable: BTreeSet<usize> = (0..o.nodes.len()).filter(|at| o.nodes[*at].k != Kind::Box).collect();
    let is_control = |at: &&usize| o.nodes[**at].k == Kind::Control;
    let numbers = |list: &mut dyn Iterator<Item = &usize>| list.map(|at| o.nodes[*at].i).filter(|i| *i > 0).collect();
    let controls = usable.iter().filter(is_control).count();

    let text = write(&o, &usable, true, Some(&goal));
    let size = tokens(&text);
    if size as f64 <= budget * 1.2 {
        let shown = numbers(&mut usable.iter());
        return Notes { text, whole: true, shown, tokens: size, controls, seen: controls, ..Notes::default() };
    }

    let rows = facts(&o, ask);
    let model = ask.model.unwrap_or(&MODEL);
    let chance = chances(&rows, model);
    let mut choice = Choice { o: &o, goal: &goal, budget, spent: 40.0, keep: BTreeSet::new(), order: vec![], sections: HashSet::new() };
    // Things the AI must never miss: messages, and an open dialog's title.
    for (at, n) in o.nodes.iter().enumerate() {
        let message = |b: &Node| b.k == Kind::Box && (b.r == "alert" || b.r == "status");
        let said = n.k == Kind::Text && n.parent().is_some_and(|p| message(&o.nodes[p])) && js::len(&n.t) < 200;
        if said || (n.k == Kind::Heading && o.info[at].top) {
            choice.add(at);
        }
    }
    let price: Vec<f64> = rows.iter().map(|r| 10.0 + cost(&o.nodes[r.at], Some(&goal)).min(60) as f64).collect();
    // What people need is rarely far down the page, and the model has learned that. But a task may name row 41
    // of a long list, so a tenth of the space goes to the best matches wherever they are.
    let tenth = choice.spent + budget * 0.1;
    for at in best(&rows, &chances(&rows, &model.without(Fact::FarDown)), &price) {
        if choice.spent >= tenth || !choice.add(at) {
            break;
        }
    }
    let mut misses = 0;
    for at in best(&rows, &chance, &price) {
        misses += usize::from(!choice.add(at));
        if misses > 12 {
            break;
        }
    }

    let text = write(&o, &choice.keep, false, Some(&goal));
    Notes {
        tokens: tokens(&text),
        text,
        whole: false,
        shown: numbers(&mut choice.order.iter()),
        controls,
        seen: choice.keep.iter().filter(is_control).count(),
        left: left_out(&o, &choice.keep),
        chance: rows.iter().zip(&chance).map(|(r, p)| (o.nodes[r.at].i, *p)).collect(),
    }
}

/// Most chance per token first
fn best(rows: &[Row], chance: &[f64], price: &[f64]) -> Vec<usize> {
    let mut all: Vec<(usize, f64)> = rows.iter().zip(chance).zip(price).map(|((r, c), p)| (r.at, c / p)).collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    all.into_iter().map(|(at, _)| at).collect()
}

/// Names the parts of the page of which nothing is shown, so the AI knows what to ask for.
fn left_out(o: &Outline, keep: &BTreeSet<usize>) -> String {
    let controls = o.info.iter().enumerate().filter(|(at, _)| o.nodes[*at].k == Kind::Control);
    let parts = js::grouped(controls.map(|(at, me)| {
        let name = match (me.region.map(|r| &o.nodes[r]).filter(|r| r.r != "main"), me.section) {
            (Some(r), _) => part(r, 24),
            (None, Some(s)) => format!("# {}", cut(&o.nodes[s].n, 28)),
            (None, None) => "top".to_string(),
        };
        (name, usize::from(!keep.contains(&at)))
    }));
    let mut parts: Vec<(String, usize)> =
        parts.into_iter().map(|(name, left)| (name, left.iter().sum())).filter(|(_, left)| *left >= 3).collect();
    parts.sort_by_key(|(_, left)| std::cmp::Reverse(*left));
    parts.iter().take(8).map(|(name, left)| format!("{name} ({left})")).collect::<Vec<_>>().join(", ")
}

/// What changed since the last look, for after an action.
pub fn changes<'a>(before: &HashSet<String>, snap: &'a Snap, max: usize) -> Vec<&'a Node> {
    if before.is_empty() {
        return vec![];
    }
    snap.nodes.iter().filter(|n| n.i > 0 && !before.contains(&sign(n))).take(max).collect()
}
