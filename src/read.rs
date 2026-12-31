//! Reading: the parts of a page's text that are about a question.

use crate::compare::{Row, compare, counted, most};
use crate::js::{self, cut};
use crate::outline::{Line, Outline, lines, outline};
use crate::types::{Kind, Snap};
use crate::words::{close, groups, keys, tokens};
use regex::Regex;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

mod excerpt;
pub use excerpt::excerpt;

/// How long a passage should get, in characters, and how long at most.
const LONG: usize = 450;
const LONGEST: usize = LONG * 13 / 10;

type Cells = BTreeMap<usize, String>;

/// A paragraph, a row, or a link that stands alone: what belongs together when a page is read as plain text.
#[derive(Clone)]
pub struct Block {
    /// where it begins in the snapshot
    pub at: usize,
    pub text: String,
    /// the pieces it was put together from: to compare rows, "star 204 fork 31" is needed in its pieces
    bits: Vec<String>,
    /// the heading above it, the row and the list it is in: their places in the snapshot
    pub section: Option<usize>,
    pub item: Option<usize>,
    pub list: Option<usize>,
    /// is a heading itself
    pub head: bool,
    /// stands in a menu, at the top or at the bottom of the page
    pub nav: bool,
    /// is a link or a button of its own
    pub link: bool,
    /// stands in the head of a table
    pub th: bool,
    cells: Option<Cells>,
}

fn is_box(o: &Outline, at: usize, role: &str) -> bool {
    o.nodes[at].k == Kind::Box && o.nodes[at].r == role
}

fn has_digit(s: &str) -> bool {
    s.bytes().any(|b| b.is_ascii_digit())
}

/// Long paragraphs in parts that end where a sentence ends, or at least a word.
fn parted(t: &str) -> Vec<String> {
    if js::len(t) <= LONGEST {
        return vec![t.to_string()];
    }
    let signs: Vec<char> = t.chars().collect();
    let line_end = |c: char| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    // Does a sentence end at this place? Then the part ends behind its quotes and brackets.
    let sentence = |at: usize| match signs.get(at) {
        None => Some(at),
        Some('.' | '!' | '?' | ';') => {
            let behind = at + 1 + signs[at + 1..].iter().take_while(|c| "\"'”’)]".contains(**c)).count();
            (signs.get(behind) == Some(&' ')).then_some(behind)
        }
        _ => None,
    };
    let word = |at: &usize| signs.get(*at).is_none_or(|c| *c == ' ');
    let mut out = Vec::new();
    let mut from = 0;
    while from < signs.len() {
        let mut size = 0;
        let fits = signs[from..].iter().take_while(|c| {
            size += c.len_utf16();
            size <= LONG && !line_end(**c)
        });
        let far = from + fits.count();
        if far == from {
            from += 1;
            continue;
        }
        let ends = || (from + 1..=far).rev();
        let to = ends().find_map(sentence).or_else(|| ends().find(word)).unwrap_or(far);
        out.push(js::trim(&signs[from..to].iter().collect::<String>()).to_string());
        from = to;
    }
    out
}

/// Adds a text to a cell that may have one already.
fn fill(cells: &mut Cells, column: usize, text: &str) {
    let cell = cells.entry(column).or_default();
    if !cell.is_empty() {
        cell.push(' ');
    }
    cell.push_str(text);
}

/// The page as blocks of plain text, in the order of the page
pub fn blocks(o: &Outline) -> Vec<Block> {
    cut_up(o, false)
}

/// `apart`: menus and what stands at the bottom of the page never go into the same block as the text before them.
fn cut_up(o: &Outline, apart: bool) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    // Can the last block go on?
    let mut open = false;
    for Line { at, text, parts } in lines(o) {
        let (n, me) = (&o.nodes[at], &o.info[at]);
        let head = n.k == Kind::Heading;
        let nav = me.region.is_some_and(|r| matches!(o.nodes[r].r.as_str(), "navigation" | "contentinfo" | "banner"));
        // A link or a button of its own is set apart from what stands before it.
        let alone = n.k == Kind::Control && parts.len() == 1;
        let field = n.k == Kind::Control && !n.v.is_empty() && !n.n.is_empty() && n.v != n.n;
        let whole = if field { format!("{}: {}", n.n, n.v) } else { text.clone() };
        for t in parted(&whole).into_iter().filter(|t| !t.is_empty()) {
            let end = |i: usize| parts.get(i + 1).map_or(text.len(), |p| p.0);
            let pieces = parts.iter().enumerate().map(|(i, p)| js::trim(&text[p.0..end(i)]).to_string());
            let bits = if t == text { pieces.filter(|b| !b.is_empty()).collect() } else { vec![t.clone()] };
            let goes_on = |b: &&mut Block| {
                (b.item, b.section) == (me.item, me.section) && js::len(&b.text) + js::len(&t) < LONGEST && !(apart && b.nav != nav)
            };
            if let Some(b) = out.last_mut().filter(|_| open && !head).filter(goes_on) {
                b.text += &format!("{} {t}", if alone { " ·" } else { "" });
                b.bits.extend(bits);
            } else {
                let table = |l: usize| o.nodes[l].parent().filter(|p| is_box(o, *p, "table"));
                let list = me.item.and(me.list).map(|l| table(l).unwrap_or(l));
                let (section, item, text) = (me.section, me.item, t.clone());
                out.push(Block { at, text, bits, section, item, list, head, nav, link: alone, th: true, cells: None });
            }
            if let Some(b) = out.last_mut() {
                b.th &= n.th.is_some_and(|x| x > 0);
                if let Some(c) = n.c.and_then(|c| usize::try_from(c).ok()) {
                    fill(b.cells.get_or_insert_default(), c, &t);
                }
            }
            open = !head;
        }
    }
    out
}

/// Cards often stand three to a row, so the page has many short lists that look alike. Together they are one.
/// Gives those lists the same name.
fn families(o: &Outline) -> HashMap<usize, String> {
    let family = |l: usize| {
        let row = o.nodes[l].parent().filter(|p| is_box(o, *p, "item"));
        if let Some(around) = row.and_then(|p| o.nodes[p].parent()).filter(|p| is_box(o, *p, "list")) {
            return format!("in {around}");
        }
        let look =
            |item: &usize| o.kids[*item].iter().take(6).map(|k| format!("{:?} {}", o.nodes[*k].k, o.nodes[*k].r)).collect::<Vec<_>>();
        match o.kids[l].iter().find(|k| is_box(o, **k, "item")) {
            Some(item) => format!("{} {}", o.nodes[l].p, look(item).join(",")),
            None => l.to_string(),
        }
    };
    let all = (0..o.nodes.len()).filter(|at| is_box(o, *at, "list"));
    let alike = js::grouped(all.map(|at| (family(at), at))).into_iter().filter(|(_, lists)| lists.len() > 1);
    alike.flat_map(|(name, lists)| lists.into_iter().map(move |l| (l, name.clone()))).collect()
}

/// One row of a list
struct Item {
    /// its blocks
    at: Vec<usize>,
    row: Row,
    th: bool,
    /// Was something left out of `full` that every row says?
    less: bool,
    full: String,
    /// `full` without what most rows say, and not too long
    text: String,
    /// the places of what is shown of it
    units: Vec<usize>,
}

/// A list or a table
struct Table {
    head: Option<Cells>,
    rows: Vec<Item>,
    /// what every row says, such as "In stock" or "Add to cart"
    same: Vec<String>,
}

impl Table {
    /// The rows without the head of the table
    fn data(&self) -> impl Iterator<Item = &Item> {
        self.rows.iter().filter(|r| !r.th)
    }
}

/// A picture, a title and a link often say the same three times.
fn once<'a>(texts: impl Iterator<Item = &'a String>) -> Vec<&'a str> {
    let all: Vec<(&str, usize)> = texts.map(|t| (t.as_str(), js::len(t))).collect();
    let said = |i: usize| {
        let (t, size) = all[i];
        let short = t.strip_suffix("...").or(t.strip_suffix('…')).map_or(t, js::trim_end);
        all.iter().enumerate().any(|(k, (x, long))| k != i && (*long > size || k < i) && x.starts_with(short))
    };
    (0..all.len()).filter(|i| !said(*i)).map(|i| all[i].0).collect()
}

/// The lists and tables of a page. In the text of a row, what every row repeats is left out.
fn tables(o: &Outline, all: &[Block], ask: &[String]) -> Vec<Table> {
    let names = families(o);
    let name = |l: usize| names.get(&l).cloned().unwrap_or_else(|| l.to_string());
    let rows = all.iter().enumerate().filter(|(_, b)| !b.nav).filter_map(|(i, b)| Some((name(b.list?), (b.item, i))));
    let lists = js::grouped(rows).into_iter().map(|(_, rows)| table(js::grouped(rows).into_iter().map(|(_, at)| at), all, ask));
    lists.filter(|l| l.data().count() >= 3).collect()
}

fn table(rows: impl Iterator<Item = Vec<usize>>, all: &[Block], ask: &[String]) -> Table {
    let item = |at: Vec<usize>| {
        let blocks = || at.iter().map(|i| &all[*i]);
        let mut cells: Option<Cells> = None;
        for (c, t) in blocks().filter_map(|b| b.cells.as_ref()).flatten() {
            fill(cells.get_or_insert_default(), *c, t);
        }
        let title = blocks().find(|b| b.head).map(|b| b.text.clone()).unwrap_or_default();
        let row = Row { cells, title, bits: blocks().flat_map(|b| b.bits.clone()).collect() };
        Item { th: blocks().all(|b| b.th), row, less: false, full: String::new(), text: String::new(), units: vec![], at }
    };
    let mut rows: Vec<Item> = rows.map(item).collect();
    let seen = counted(rows.iter().map(|r| r.row.bits.as_slice()));
    let often = |n: usize| n > 3 && n as f64 >= 0.6 * rows.len() as f64;
    let dull = |t: &str| often(seen[t]) && !has_digit(t) && !keys(t).iter().any(|w| ask.contains(w));
    let dull: HashSet<String> = seen.keys().filter(|t| dull(t)).map(|t| t.to_string()).collect();
    let mut known = HashSet::new();
    let bits = rows.iter().flat_map(|r| &r.row.bits).filter(|t| dull.contains(*t) && known.insert(t.as_str()));
    let same: Vec<String> = bits.filter(|t| rows.iter().all(|r| r.th || r.row.bits.contains(t))).cloned().collect();
    for r in &mut rows {
        let bits = once(r.row.bits.iter().filter(|t| !same.contains(t)));
        r.less = bits.len() < r.row.bits.len();
        let whole = || r.at.iter().map(|i| all[*i].text.as_str()).collect::<Vec<_>>().join(" ");
        r.full = js::narrow(&if r.less { bits.join(" · ") } else { whole() });
        r.text = cut(&js::narrow(&once(r.row.bits.iter().filter(|t| !dull.contains(*t))).join(" · ")), 220);
    }
    Table { head: rows.iter().find(|r| r.th).and_then(|r| r.row.cells.clone()), rows, same }
}

/// What can be shown of a page: its blocks, but every row of a list as one line, and what all rows repeat only once.
fn units(o: &Outline, raw: Vec<Block>, tables: &mut [Table]) -> Vec<Block> {
    let mut place = HashMap::new();
    for (t, table) in tables.iter().enumerate() {
        for (r, row) in table.rows.iter().enumerate() {
            place.extend(row.at.iter().map(|i| (*i, (t, r))));
        }
    }
    let mut all = Vec::with_capacity(raw.len());
    for (i, b) in raw.into_iter().enumerate() {
        let Some((t, r)) = place.get(&i).copied() else {
            all.push(b);
            continue;
        };
        let Table { rows, same, .. } = &mut tables[t];
        let last = r + 1 == rows.len() && rows[r].at.last() == Some(&i) && !same.is_empty();
        let row = &mut rows[r];
        let section = b.item.and_then(|item| o.info[item].section);
        let line = |text: String, link: bool| Block { text, section, head: false, link, ..b.clone() };
        let end = last.then(|| line(format!("(in every row: {})", same.join(" · ")), false));
        // A long comment stays in its parts, and a part of the page with a heading is no row of a list.
        if js::len(&row.full) > LONGEST || (!row.row.title.is_empty() && !row.less) {
            row.units.push(all.len());
            all.push(b);
        } else if row.at.first() == Some(&i) {
            row.units.push(all.len());
            all.push(line(row.full.clone(), b.link && row.at.len() == 1));
        }
        all.extend(end);
    }
    all
}

/// How well does each block fit to the question? BM25, forgiving other word forms and words that mean the same.
/// `sizes` are the numbers of key words in the blocks.
fn scores(all: &[Block], ask: &[String], question: &str) -> (Vec<f64>, Vec<usize>) {
    static VALUE: LazyLock<Regex> =
        LazyLock::new(|| js::re("how (many|much|old|long|far)|price|cost|when|date|year|number|score|rating|percent|population|size", "i"));
    let bags: Vec<Vec<String>> = all.iter().map(|b| keys(&b.text)).collect();
    let sizes: Vec<usize> = bags.iter().map(Vec::len).collect();
    let on = counted(bags.iter().map(Vec::as_slice));
    let mean = sizes.iter().sum::<usize>() as f64 / sizes.len().max(1) as f64;
    let mean = if mean == 0.0 { 1.0 } else { mean };
    let fit = |w: &str, q: &str| match close(w, q) {
        _ if w == q => 1.0,
        c if c > 0.8 => 0.7,
        _ if groups(w).iter().any(|g| groups(q).contains(g)) => 0.35,
        _ => 0.0,
    };
    let fits: HashMap<&str, Vec<f64>> = on.keys().map(|w| (*w, ask.iter().map(|q| fit(w, q)).collect())).collect();
    let rare = |w: &str| (1.0 + (all.len() as f64 + 1.0) / (*on.get(w).unwrap_or(&0) as f64 + 0.5)).ln();
    let rare: Vec<f64> = ask.iter().map(|q| rare(q)).collect();
    let value = VALUE.is_match(question);
    let score = |(b, bag): (&Block, &Vec<String>)| {
        let words: Vec<&Vec<f64>> = bag.iter().map(|w| &fits[w.as_str()]).collect();
        let long = 1.2 * (0.25 + (0.75 * bag.len() as f64) / mean);
        let mut s = 0.0;
        for (q, rare) in rare.iter().enumerate() {
            let f = words.iter().fold(0.0, |f, w| f + w[q]);
            s += rare * ((f * 2.2) / (f + long));
        }
        s *= if value && has_digit(&b.text) { 1.15 } else { 1.0 };
        // A lone link is the name of another page, not an answer.
        s * if b.nav {
            0.4
        } else if b.link && b.bits.len() == 1 && bag.len() < 5 {
            0.6
        } else {
            1.0
        }
    };
    let mut score: Vec<f64> = all.iter().zip(&bags).map(score).collect();
    // A passage after a good heading is good as well.
    let heads: HashMap<usize, usize> = all.iter().enumerate().filter(|(_, b)| b.head).map(|(i, b)| (b.at, i)).collect();
    for (i, b) in all.iter().enumerate().filter(|(_, b)| !b.head) {
        if let Some(h) = b.section.and_then(|s| heads.get(&s)) {
            score[i] += 0.5 * score[*h];
        }
    }
    (score, sizes)
}

/// "Which is the cheapest?" is about a list as a whole, also about the rows that share no word with the question.
/// Gives the lists that are worth a look, the best one first.
fn ranked(tables: Vec<Table>, score: &[f64]) -> Vec<(f64, Table)> {
    let worth = |l: &Table| {
        let size = l.data().count() as f64;
        let mut top: Vec<f64> = l.rows.iter().map(|r| r.units.iter().map(|i| score[*i]).fold(f64::NEG_INFINITY, f64::max)).collect();
        top.sort_by(|a, b| b.total_cmp(a));
        top.truncate(3);
        let digits = l.data().filter(|r| has_digit(&r.text)).count() as f64 / size;
        (top.iter().fold(0.0, |a, x| a + x) / top.len() as f64 + 1.0) * (0.4 + digits) * (0.4 + size / 15.0).min(1.0)
    };
    let mut all: Vec<(f64, Table)> = tables.into_iter().map(|l| (worth(&l), l)).collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all
}

/// What comparing the rows of the best lists tells
fn facts(tables: &[(f64, Table)], question: &str) -> String {
    let good = tables.iter().filter(|(worth, _)| *worth > 0.3 * tables[0].0).take(5);
    let rows = |l: &Table| compare(l.head.as_ref(), &l.data().map(|r| &r.row).collect::<Vec<_>>(), question);
    let mut all: Vec<_> = good.filter_map(|(_, l)| rows(l)).collect();
    all.sort_by_key(|f| !f.fits);
    let first = usize::from(!all.is_empty());
    all.truncate(all.iter().filter(|f| f.fits).count().clamp(first, 2));
    all.into_iter().map(|f| f.text).collect::<Vec<_>>().join("\n")
}

/// The whole page, without menus that have nothing to do with the question
fn whole(all: &[Block], score: &[f64], sizes: &[usize], facts: &str) -> String {
    let menu = |i: usize| {
        let b: &Block = &all[i];
        !b.head && score[i] == 0.0 && sizes[i] < 6 && (b.nav || (b.link && b.bits.len() == 1))
    };
    let rest: usize = (0..all.len()).filter(|i| !menu(*i)).map(|i| tokens(&all[i].text)).sum();
    let mut out: Vec<String> = if facts.is_empty() { vec![] } else { vec![facts.to_string()] };
    let mut i = 0;
    while i < all.len() {
        let long = (i..all.len()).take_while(|k| menu(*k)).count();
        if long >= 8 && rest >= 100 {
            let first: Vec<&str> = all[i..i + 3].iter().map(|b| b.text.as_str()).collect();
            out.push(format!("(menu: {} … +{})", first.join(" · "), long - 3));
            i += long;
        } else {
            out.push(if all[i].head { format!("# {}", all[i].text) } else { all[i].text.clone() });
            i += 1;
        }
    }
    out.join("\n")
}

/// The passages that were chosen, and what they cost
struct Choice<'a> {
    o: &'a Outline<'a>,
    all: &'a [Block],
    score: &'a [f64],
    budget: f64,
    spent: f64,
    keep: BTreeMap<usize, String>,
    /// the headings that are paid for
    heads: HashSet<usize>,
}

impl Choice<'_> {
    /// The heading to print above a passage, unless the passage begins with it.
    fn above(&self, i: usize, text: &str) -> Option<usize> {
        self.all[i].section.filter(|h| !text.starts_with(js::slice(&self.o.nodes[*h].n, 0, 40)))
    }

    fn take(&mut self, i: usize, text: &str) -> bool {
        if self.keep.contains_key(&i) {
            return true;
        }
        let head = self.above(i, text);
        let title = head.filter(|h| !self.heads.contains(h)).map_or(0, |h| tokens(&self.o.nodes[h].n) + 2);
        let cost = (tokens(text) + 1 + title) as f64;
        let much = self.spent + cost > self.budget;
        if much && !self.keep.is_empty() {
            return false;
        }
        self.keep.insert(i, if much { cut(text, (self.budget * 4.0).max(1.0) as usize) } else { text.to_string() });
        self.spent += cost;
        self.heads.extend(head);
        true
    }

    /// The passages, the best first. A heading is no passage.
    fn order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.all.len()).filter(|i| !self.all[*i].head).collect();
        order.sort_by(|a, b| self.score[*b].total_cmp(&self.score[*a]));
        order
    }

    /// If the question compares the rows of a list, most of the room is for these rows.
    fn compared(&mut self, order: &[usize], tables: &[(f64, Table)]) {
        if let Some((_, best)) = tables.first() {
            self.best(order, self.budget * 0.35);
            self.rows(&best.rows);
        }
    }

    /// Takes the best passages, until this much is spent.
    fn best(&mut self, order: &[usize], limit: f64) {
        let mut misses = 0;
        for i in order {
            if (!self.keep.is_empty() && self.score[*i] <= 0.0) || self.spent >= limit {
                break;
            }
            misses += usize::from(!self.take(*i, &self.all[*i].text));
            if misses > 30 {
                break;
            }
        }
    }

    /// Takes the rows of a list from the top, as many as fit, and says how many did not.
    fn rows(&mut self, rows: &[Item]) {
        let mut end = None;
        let mut more = 0;
        for r in rows.iter().filter(|r| !r.units.is_empty()) {
            if r.units.iter().any(|i| self.keep.contains_key(i)) {
                continue;
            }
            if more == 0 && self.take(r.units[0], &r.text) {
                self.keep.extend(r.units[1..].iter().map(|i| (*i, String::new())));
                end = Some(r.units[0]);
            } else {
                more += 1;
            }
        }
        if let Some(text) = end.filter(|_| more > 0).and_then(|end| self.keep.get_mut(&end)) {
            *text += &format!("\n… +{more} rows that did not fit");
        }
    }

    fn write(&self, facts: &str) -> String {
        let mut out: Vec<&str> = if facts.is_empty() { vec![] } else { vec![facts] };
        let titles: HashMap<usize, String> = self.heads.iter().map(|h| (*h, format!("# {}", self.o.nodes[*h].n))).collect();
        let mut last = None;
        for (i, text) in self.keep.iter().filter(|(_, text)| !text.is_empty()) {
            let head = self.above(*i, text);
            if let Some(h) = head.filter(|_| head != last) {
                out.push(&titles[&h]);
            }
            last = head;
            out.push(text);
        }
        out.join("\n")
    }
}

/// The text of a page that is about `question`. `budget` is in tokens, version 1 took 900 when nothing was said.
/// `labels` are words that probably stand next to the answer, or nothing.
pub fn passages(snap: &Snap, question: &str, budget: f64, labels: &str) -> String {
    let some = |text: &str| if text.is_empty() { "(no text)".to_string() } else { text.to_string() };
    let o = outline(snap);
    let raw = blocks(&o);
    let mut known = HashSet::new();
    let ask: Vec<String> = keys(&format!("{question} {labels}")).into_iter().filter(|w| known.insert(w.clone())).collect();
    let mut tables = tables(&o, &raw, &ask);
    let all = units(&o, raw, &mut tables);
    let (score, sizes) = scores(&all, &ask, question);
    let tables = if most(question) { ranked(tables, &score) } else { vec![] };
    let facts = facts(&tables, question);
    // A page that is only a little too long is better shown as it is.
    let whole = whole(&all, &score, &sizes, &facts);
    if tokens(&whole) as f64 <= budget * 1.2 {
        return some(&whole);
    }
    let spent = tokens(&facts) as f64;
    let mut choice = Choice { o: &o, all: &all, score: &score, budget, spent, keep: BTreeMap::new(), heads: HashSet::new() };
    let order = choice.order();
    choice.compared(&order, &tables);
    choice.best(&order, budget);
    some(js::slice(&choice.write(&facts), 0, (budget * 6.0) as usize))
}
