//! Comparing the rows of a list. Language models are bad at finding the largest number
//! in a long list, and a long list does not fit into a short text. Code is good at both.

use crate::dates::milliseconds;
use crate::js::{self, cut};
use crate::words::{close, keys};
use regex::Regex;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

/// Words of this form that compare nothing, although they end like "largest"
const NO_MOST: &str = "interest|request|suggest|conquest|harvest|contest|digest|protest|arrest|budapest|bucharest|everest|manifest|invest|forest|honest|modest|guest|quest|attest|detest|(?:north|south|mid)?west|crest|chest|priest|tempest|ingest|vest|pest|nest|rest|unrest|test|zest|jest|fest";
const MONTHS: &str = "(?:jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*";
const DIGITS: &str = r"[-−+]?\d(?:[\d.,]*\d)?(?:[eE]\+?\d+)?";

type Pattern = LazyLock<Regex>;
type Fancy = LazyLock<fancy_regex::Regex>;

static LOW: Pattern = LazyLock::new(|| {
    js::re(
        r"\b(cheap\w*|low(?:er|est)|least|less|few(?:er|est)|small(?:er|est)|short(?:er|est)|earl(?:ier|iest)|old(?:er|est)|under|below|light(?:er|est)|near(?:er|est)|clos(?:er|est))\b",
        "i",
    )
});
static HIGH: Pattern = LazyLock::new(|| {
    js::re(
        r"\b(expensive|high(?:er|est)|most|more|larg(?:er|est)|big(?:ger|gest)|tall(?:er|est)|long(?:er|est)|great(?:er|est)|new(?:er|est)|latest|top|over|above|heav(?:ier|iest))\b",
        "i",
    )
});
static LIMIT: Pattern = LazyLock::new(|| {
    js::re(
        r"\b(under|below|less than|fewer than|cheaper than|lower than|at most|up to|over|above|more than|higher than|at least)\s+([$€£¥₹]?)\s?(\d[\d.,]*)",
        "i",
    )
});
static MONEY: Pattern =
    LazyLock::new(|| js::re(r"price|cost|cheap|expensive|pay|spend|money|[$€£¥₹]|\b(dollar|euro|pound|usd|eur|gbp)s?\b", "i"));
static DATE: Pattern =
    LazyLock::new(|| js::re(&format!(r"\b(?:\d{{4}}-\d\d-\d\d|\d{{1,2}} {MONTHS}\.? \d{{4}}|{MONTHS}\.? \d{{1,2}},? \d{{4}})\b"), "i"));
static NUMBER: Fancy =
    LazyLock::new(|| js::fancy(&format!(r"([$€£¥₹]\s?)?(?<![\p{{L}}\d.,])({DIGITS})(?!\d)(?:\s?([$€£¥₹%]|\p{{L}}{{2,}}))?"), "gu"));
static TITLED: Fancy = LazyLock::new(|| {
    js::fancy(&format!(r"(?<!\p{{L}})(\p{{L}}{{3,}})\s*(?:\([^)]{{1,20}}\))?\s*:\s*([$€£¥₹]?)\s?({DIGITS})(?![\d:])"), "gu")
});

/// What a comparing word is about, when the question does not say it.
static ABOUT: LazyLock<Vec<(Regex, Regex)>> = LazyLock::new(|| {
    [
        (r"\b(inhabitants?|people|populous|populated)\b", "population"),
        (r"\b(tall|high)(er|est)?\b", "height|elevation|altitude"),
        (r"\blong(er|est)?\b", "length|duration|distance"),
        (r"\b(big|large|small)(g?er|g?est|st)?\b", "size|area|population"),
        (
            r"\b(new|old|late|earl|young)(er|est|st|ier|iest)?\b",
            r"date|year|released|built|founded|created|updated|published|completed|age\b",
        ),
        (r"\bheav(y|ier|iest)\b|\blight(er|est)\b", "weight|mass"),
        (r"\b(fast|slow)(er|est)?\b", "speed|time"),
    ]
    .map(|(word, title)| (js::re(word, "i"), js::re(title, "i")))
    .into()
});

/// Is this a question that can only be answered by looking at all the rows of a list? `MOST` in version 1
pub fn most(question: &str) -> bool {
    static MOST: Fancy = LazyLock::new(|| {
        let than = "(?:more|less|fewer|later|earlier|older|newer|higher|lower) than";
        let limit = r"(?:under|over|below|above|between|at least|at most|up to) \W?\d+";
        js::fancy(&format!(r"\b(cheap|expensive|most|least|worst|top|{than}|{limit}|(?!(?:{NO_MOST})\b)\w+est)\b"), "i")
    });
    MOST.is_match(question).unwrap_or(false)
}

/// "2,717" is 2717, "1.299,00" is 1299, "3.4.5" is not a number (`NAN`).
pub fn number(s: &str, money: bool) -> f64 {
    static ENGLISH: Pattern = LazyLock::new(|| js::re(r"^[-+]?\d{1,3}(,\d{3})+(\.\d+)?$", ""));
    static GERMAN: Pattern = LazyLock::new(|| js::re(r"^[-+]?\d{1,3}(\.\d{3})+,\d+$|^[-+]?\d{1,3}(\.\d{3}){2,}$", ""));
    static THOUSANDS: Pattern = LazyLock::new(|| js::re(r"^\d{1,3}\.\d{3}$", ""));
    static COMMA: Pattern = LazyLock::new(|| js::re(r"^[-+]?\d+,\d+$", ""));
    let t = s.replacen('−', "-", 1);
    let t = if ENGLISH.is_match(&t) {
        t.replace(',', "")
    } else if GERMAN.is_match(&t) || (money && THOUSANDS.is_match(&t)) {
        t.replace('.', "").replacen(',', ".", 1)
    } else if COMMA.is_match(&t) {
        t.replacen(',', ".", 1)
    } else {
        t
    };
    js::to_number(&t)
}

/// One row of a list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    /// the columns of a table, `None` if it is no table
    pub cells: Option<BTreeMap<usize, String>>,
    pub bits: Vec<String>,
    pub title: String,
}

/// What came out of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Compared {
    pub text: String,
    /// is it about what was asked?
    pub fits: bool,
}

fn is_money(s: &str) -> bool {
    s.contains(['$', '€', '£', '¥', '₹'])
}

fn letters(s: &str) -> usize {
    static LETTER: Pattern = LazyLock::new(|| js::re(r"\p{L}", "u"));
    LETTER.find_iter(s).count()
}

/// Is this cell only a value, such as "£12", "44" or "163 (+ 2 below ground)"?
fn only(t: &str) -> bool {
    static BEGINS: Pattern = LazyLock::new(|| js::re(r"^[^\p{L}\d]{0,3}\d", "u"));
    BEGINS.is_match(t) && (letters(t) as f64) < 0.6 * js::len(t) as f64
}

/// Is this words, and not a date or a picture?
fn wordy(t: &str) -> bool {
    letters(t) >= 2 && !t.starts_with("image: ") && !DATE.is_match(t)
}

/// What a value belongs to: a column of a table, or a unit such as "points" or "£"
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Key {
    Column(usize),
    Unit(String),
}

#[derive(Clone, Debug)]
struct Value {
    v: f64,
    /// how it is written
    t: String,
    day: bool,
    /// the row it stands in
    k: usize,
}

/// The values in a row: by column in a table, by unit anywhere else. The first one of each counts.
#[derive(Default)]
struct Values(Vec<(Key, Value)>);

impl Values {
    fn of(k: usize, row: &Row, titled: bool) -> Self {
        let mut all = Values::default();
        let Some(cells) = &row.cells else {
            row.bits.iter().for_each(|bit| all.units(k, bit));
            return all;
        };
        for (col, t) in cells {
            if let Some(day) = DATE.find(t).map(|m| m.as_str()) {
                let v = milliseconds(&day.replacen('.', "", 1));
                all.put(Key::Column(*col), Value { v, t: day.to_string(), day: true, k });
            } else if only(t) {
                if let Some(m) = NUMBER.captures(t).ok().flatten() {
                    let part = |n: usize| m.get(n).map_or("", |x| x.as_str());
                    let v = number(part(2), is_money(if part(1).is_empty() { part(3) } else { part(1) }));
                    let unit = if is_money(part(3)) || part(3) == "%" { part(3) } else { "" };
                    all.put(Key::Column(*col), Value { v, t: format!("{}{}{unit}", part(1), part(2)), day: false, k });
                }
            } else if !titled {
                all.units(k, t);
            }
        }
        all
    }

    fn has(&self, key: &Key) -> bool {
        self.0.iter().any(|(have, _)| have == key)
    }

    fn put(&mut self, key: Key, value: Value) {
        if !value.v.is_nan() && !self.has(&key) {
            self.0.push((key, value));
        }
    }

    fn put_unit(&mut self, unit: &str, v: f64, t: &str, k: usize) {
        self.put(Key::Unit(unit.to_lowercase()), Value { v, t: t.to_string(), day: false, k });
    }

    /// Finds "stars 1,204", "Population: 84,000" and "204 points" in a text.
    fn units(&mut self, k: usize, bit: &str) {
        static BEFORE: Pattern = LazyLock::new(|| js::re(r"^(\p{L}{3,})s?:?\s([\d.,]*\d)$", "u"));
        static AGO: Pattern = LazyLock::new(|| js::re(r"^\s*ago\b", ""));
        static MONTH: Pattern = LazyLock::new(|| js::re(&format!("^{MONTHS}$"), "i"));
        static NOT_A_UNIT: Pattern =
            LazyLock::new(|| js::re("^(of|and|or|by|to|in|on|at|am|pm|st|nd|rd|th|the|for|from|with|is|out|via)$", "i"));
        // Without a digit there is nothing to find.
        if !bit.bytes().any(|b| b.is_ascii_digit()) {
            return;
        }
        if let Some(m) = BEFORE.captures(js::trim(bit)) {
            return self.put_unit(&m[1], number(&m[2], false), &m[2], k);
        }
        let mut titles = false;
        for m in TITLED.captures_iter(bit).flatten() {
            titles = true;
            self.put_unit(&m[1], number(&m[3], !m[2].is_empty()), &format!("{}{}", &m[2], &m[3]), k);
        }
        if titles {
            return;
        }
        for m in NUMBER.captures_iter(bit).flatten() {
            let (all, sign, word) = (&m[0], m.get(1).map_or("", |x| js::trim(x.as_str())), m.get(3).map_or("", |x| x.as_str()));
            if AGO.is_match(&bit[m.get(0).map_or(0, |x| x.end())..]) || MONTH.is_match(word) {
                continue;
            }
            if !sign.is_empty() {
                self.put_unit(sign, number(&m[2], true), js::trim(all), k);
            } else if !word.is_empty() && !NOT_A_UNIT.is_match(word) {
                let unit = singular(&word.to_lowercase());
                self.put_unit(&unit, number(&m[2], is_money(&unit)), if unit == "number" { &m[2] } else { js::trim(all) }, k);
            } else if js::trim(bit) == js::trim(all) {
                self.put_unit("number", number(&m[2], false), &m[2], k);
            }
        }
    }
}

/// "points" and "point" are the same unit.
fn singular(word: &str) -> String {
    let short =
        word.strip_suffix('s').filter(|w| w.chars().rev().take(3).filter(|c| letters(c.encode_utf8(&mut [0; 4])) == 1).count() == 3);
    short.unwrap_or(word).to_string()
}

/// How often does each text stand in the rows? Twice in one row counts once.
pub(crate) fn counted<'a>(rows: impl Iterator<Item = &'a [String]>) -> HashMap<&'a str, usize> {
    let mut seen = HashMap::new();
    for bits in rows {
        for t in bits.iter().map(String::as_str).collect::<HashSet<_>>() {
            *seen.entry(t).or_insert(0) += 1;
        }
    }
    seen
}

/// Are these names good to tell the rows apart?
fn tell_apart(names: &[&str], rows: usize) -> bool {
    names.len() as f64 >= 0.7 * rows as f64 && names.iter().collect::<HashSet<_>>().len() as f64 >= 0.8 * names.len() as f64
}

/// What the rows are called: by a column of names, by a heading each, or by the first words that differ from row to row.
struct Names<'a> {
    rows: &'a [&'a Row],
    column: Option<usize>,
    titled: bool,
    seen: HashMap<&'a str, usize>,
}

impl<'a> Names<'a> {
    fn new(rows: &'a [&'a Row]) -> Self {
        let table = rows.iter().filter(|r| r.cells.is_some()).count() as f64 > rows.len() as f64 / 2.0;
        let cell = |r: &'a Row, c: usize| r.cells.as_ref().and_then(|cells| cells.get(&c)).map(String::as_str);
        let good = |c: &usize| tell_apart(&rows.iter().filter_map(|r| cell(r, *c)).filter(|t| wordy(t)).collect::<Vec<_>>(), rows.len());
        let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).filter(|t| !t.is_empty()).collect();
        Names {
            rows,
            column: (0..6).filter(|_| table).find(good),
            // Cards mostly have a heading each.
            titled: tell_apart(&titles, rows.len()),
            seen: counted(rows.iter().map(|r| r.bits.as_slice())),
        }
    }

    fn of(&self, k: usize) -> String {
        let r = self.rows[k];
        let own = |t: &&String| wordy(t) && self.seen[t.as_str()] as f64 <= (0.3 * self.rows.len() as f64).max(1.0);
        let named = self.column.and_then(|c| r.cells.as_ref()?.get(&c)).cloned();
        let title = || Some(r.title.clone()).filter(|t| self.titled && !t.is_empty());
        let words = || match &r.cells {
            Some(cells) => Some(cells.values().take(2).map(String::as_str).collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty()),
            None => r.bits.iter().find(own).cloned(),
        };
        cut(&named.or_else(title).or_else(words).or_else(|| r.bits.first().cloned()).unwrap_or_default(), 60)
    }
}

/// "under $50": the word, the sign of the money, and the number
struct Limit {
    word: String,
    sign: String,
    to: String,
    less: bool,
}

impl Limit {
    fn new(question: &str) -> Option<Self> {
        let m = LIMIT.captures(question)?;
        let word = m[1].to_lowercase();
        let less = ["under", "below", "less", "fewer", "cheaper", "lower", "most", "up to"].iter().any(|w| word.contains(w));
        let to = m[3].strip_suffix(['.', ',']).unwrap_or(&m[3]).to_string();
        Some(Limit { sign: m[2].to_string(), word, to, less })
    }

    fn keeps(&self, v: f64) -> bool {
        let to = number(&self.to, !self.sign.is_empty());
        let equal = v == to && ["most", "up to", "least"].iter().any(|w| self.word.contains(w));
        equal || if self.less { v < to } else { v > to }
    }

    /// "3 of 20 are under $50: ..."
    fn tell(&self, all: &[&Value], name: &dyn Fn(&Value) -> String) -> String {
        let some: Vec<&&Value> = all.iter().filter(|x| self.keeps(x.v)).collect();
        let list: Vec<String> = some.iter().take(15).map(|x| format!("{} {}", name(x), x.t)).collect();
        let list = if list.is_empty() { String::new() } else { format!(": {}", list.join("; ")) };
        let more = if some.len() > 15 { " …" } else { "" };
        format!("{} of {} are {} {}{}{list}{more}", some.len(), all.len(), self.word, self.sign, self.to)
    }
}

/// "highest £59.99 (A Light in the Attic)", or the lowest
fn extreme(all: &[&Value], high: bool, name: &dyn Fn(&Value) -> String) -> String {
    let better = |a: f64, x: f64| if high { x > a } else { x < a };
    let v = all.iter().fold(all[0].v, |a, x| if better(a, x.v) { x.v } else { a });
    let at: Vec<&&Value> = all.iter().filter(|x| x.v == v).collect();
    let word = match (at[0].day, high) {
        (true, true) => "latest",
        (true, false) => "earliest",
        (false, true) => "highest",
        (false, false) => "lowest",
    };
    let names: Vec<String> = at.iter().take(3).map(|x| name(x)).collect();
    let more = if at.len() > 3 { format!(" and {} more", at.len() - 3) } else { String::new() };
    format!("{word} {} ({}{more})", at[0].t, names.join("; "))
}

/// The lowest and highest rows of a list, and the rows on the right side of a limit.
/// `head` are the titles of the columns, if there are any. Nothing if there is nothing to compare.
pub fn compare(head: Option<&BTreeMap<usize, String>>, rows: &[&Row], question: &str) -> Option<Compared> {
    static SUM: Pattern = LazyLock::new(|| js::re(r"^(grand |sub)?(totals?|sum|average|mean|overall)\b", "i"));
    let begins = |r: &Row| match &r.cells {
        Some(cells) => cells.values().find(|t| wordy(t)).cloned(),
        None => r.bits.iter().find(|t| wordy(t)).cloned(),
    };
    let rows: Vec<&Row> = rows.iter().copied().filter(|r| !begins(r).is_some_and(|t| SUM.is_match(&t))).collect();
    if rows.len() < 3 {
        return None;
    }
    let got: Vec<Values> = rows.iter().enumerate().map(|(k, r)| Values::of(k, r, head.is_some())).collect();
    let columns = js::grouped(got.iter().flat_map(|g| g.0.iter().map(|(key, x)| (key, x))));
    let names = Names::new(&rows);
    let ask = keys(question);
    let limit = Limit::new(question);
    let (low, high) = (LOW.is_match(question), HIGH.is_match(question));
    let mut lines: Vec<Compared> = Vec::new();
    for (key, all) in columns {
        let share = |part: f64| part * rows.len() as f64;
        let size = all.len() as f64;
        // Is there enough to compare, and more than a count of the rows?
        let steps = all.windows(2).all(|x| x[1].v == x[0].v || x[1].v == x[0].v + 1.0);
        if all.len() < 3 || size < share(0.4) || steps {
            continue;
        }
        let label = match key {
            Key::Column(c) => head.and_then(|h| h.get(c)).cloned().unwrap_or_else(|| format!("column {}", c + 1)),
            Key::Unit(unit) => unit.clone(),
        };
        let fits = ABOUT.iter().any(|(word, title)| word.is_match(question) && title.is_match(&label))
            || ((is_money(&label) || is_money(&all[0].t)) && MONEY.is_match(question))
            || keys(&label).iter().any(|w| ask.iter().any(|q| close(w, q) > 0.8));
        // Some lists put the name in one row and the numbers in the next.
        let lone = all.iter().filter(|x| x.k > 0 && !got[x.k - 1].has(key)).count() as f64;
        let split = matches!(key, Key::Unit(_)) && size <= share(0.6) && lone >= 0.8 * size;
        let name = |x: &Value| names.of(if split { x.k.saturating_sub(1) } else { x.k });
        if (all.iter().map(|x| name(x)).collect::<HashSet<_>>().len() as f64) < 0.5 * size {
            continue;
        }
        let text = match limit.as_ref().filter(|_| fits) {
            Some(limit) => limit.tell(&all, &name),
            None if low == high => format!("{}, {}", extreme(&all, false, &name), extreme(&all, true, &name)),
            None => extreme(&all, high, &name),
        };
        let few = if size < share(0.9) && !split { format!(" (only {} rows have a number here)", all.len()) } else { String::new() };
        lines.push(Compared { fits, text: format!("- {label}: {text}{few}") });
    }
    let fits = lines.iter().any(|l| l.fits);
    let best: Vec<String> = lines.into_iter().filter(|l| l.fits || !fits).take(5).map(|l| l.text).collect();
    let title = format!("Worked out over ALL {} rows of a list on this page, also those not shown below:", rows.len());
    (!best.is_empty()).then(|| Compared { fits, text: format!("{title}\n{}", best.join("\n")) })
}
