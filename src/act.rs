//! Hands: carries out one command and finds out what really happened.
//!
//! An action that did not arrive is tried in another way. An action that did arrive is never
//! repeated, because the second click on "Pay" would be a second payment.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::dates::date_value;
use crate::engine::{Page, Press, Request, Settle};
use crate::guard::{self, Aim, Guard, Question, file_of, lead, risky, wants_person};
use crate::js::{self, cut};
use crate::notes::{line, row_label};
use crate::outline::outline;
use crate::rank::{sign, signs};
use crate::read::passages;
use crate::say::tell;
use crate::seek::seek;
use crate::trail::Print;
use crate::types::{Cmd, Error, Kind, Node, Result, Snap, Verb, Where};

/// What the page has said in a message box
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Said {
    /// `alert`, `confirm` or `prompt`
    pub kind: String,
    pub text: String,
    /// was it answered yes?
    #[serde(deserialize_with = "yes")]
    pub answer: bool,
    /// it was answered no, because a person has to say yes first
    pub held: bool,
}

/// A `prompt` was answered with a text, and that is no "yes".
fn yes<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<bool, D::Error> {
    Ok(serde_json::Value::deserialize(d)?.as_bool().unwrap_or(false))
}

/// What came of a command
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub ok: bool,
    /// one short sentence for the history
    pub say: String,
    /// what went wrong, if it is not ok
    pub why: String,
    /// the page as it is now
    pub snap: Arc<Snap>,
    pub here: Where,
    /// are we on another page now?
    pub moved: bool,
    /// it arrived, but nothing on the page has changed
    pub idle: bool,
    /// a person has to say yes first
    pub blocked: bool,
    /// what is new on the page
    pub fresh: Vec<Node>,
    /// controls that belong to something new, but look like others that were there before
    pub more: Vec<Node>,
    /// what has left the page
    pub gone: Vec<Node>,
    /// the box on top that is closed now
    pub shut: Option<Node>,
    /// what the command was about
    pub node: Option<Node>,
    /// how to find that again
    pub print: Option<Print>,
    /// the same for the place where something was dragged to
    pub to: Option<Print>,
    /// the answer to `read`
    pub text: Option<String>,
    /// what was taken from a list
    pub chose: Option<String>,
    /// what the page has said in message boxes
    pub said: Vec<Said>,
    /// the last request that the site has refused
    pub bad: Option<Request>,
}

/// What helps to find the control that a command means
#[derive(Clone, Copy, Default)]
pub struct Aid<'a> {
    /// how likely each control is what the task needs, by its number
    pub chance: Option<&'a HashMap<u32, f64>>,
    /// the page before the last command
    pub old: Option<&'a Snap>,
}

/// Things that can be typed into
const FIELD: [&str; 11] =
    ["textbox", "searchbox", "password", "spinbutton", "slider", "date", "time", "datetime", "month", "week", "color"];

macro_rules! pattern {
    ($name:ident, $text:expr, $flags:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| js::re($text, $flags));
    };
}
pattern!(SPACES, r"\s+", "");
pattern!(SIGNS, r"[^\p{L}\p{N}]", "u");
pattern!(DRAWN, r"\b(switch|icon|picture|dot|box)$", "");
pattern!(SENTENCE, r"[.!?]\s+", "");
pattern!(SITE, r"^https?:\/\/[^/]+", "");

/// "Yes", in some languages
static YES: LazyLock<fancy_regex::Regex> = LazyLock::new(|| {
    js::fancy(
        r"^(yes|ok|okay|sure|confirm|agree|i agree|i['’]?m sure|continue|proceed|go ahead|ja|bestätigen|weiter|fortfahren|oui|confirmer|continuer|s[iíì]|confirmar|continuar|sim|conferma|continua|bevestigen|doorgaan)(?![\p{L}\d])",
        "iu",
    )
});

fn same(a: &str, b: &str) -> bool {
    let plain = |s| js::trim(&SPACES.replace_all(s, " ")).to_string();
    plain(a) == plain(b)
}

/// A field may rewrite what was typed: 5550199 becomes 555-0199.
fn alike(a: &str, b: &str) -> bool {
    let bare = |s: &str| SIGNS.replace_all(&s.to_lowercase(), "").into_owned();
    bare(a) == bare(b)
}

/// The first text that is not empty
fn first<'a>(all: &[&'a str]) -> &'a str {
    all.iter().find(|t| !t.is_empty()).unwrap_or(&"")
}

/// What a thing on the page is called
fn plain_name(n: &Node) -> String {
    let guess = match n.guess.as_str() {
        "" => String::new(),
        guess => format!("{guess}{}", if DRAWN.is_match(guess) { "" } else { " (picture)" }),
    };
    cut(if n.k == Kind::Text { &n.t } else { first(&[&n.n, &n.ph, &n.v, &guess, &n.u, "no name"]) }, 60)
}

fn name_of(aim: &Aim) -> String {
    if aim.whose.is_empty() { plain_name(&aim.node) } else { format!("{}\" of \"{}", plain_name(&aim.node), aim.whose) }
}

/// Headings and boxes come and go together with what is in them. That says enough.
fn news(n: &Node) -> bool {
    n.i != 0 && n.k != Kind::Heading && n.k != Kind::Box
}

/// "Add to cart" says little. Of what? Of the row it stands in.
fn whose(node: &Node, snap: &Snap) -> String {
    let o = outline(snap);
    let at = o.nodes.iter().position(|n| n.i == node.i);
    let Some((at, item)) = at.and_then(|at| Some((at, o.info[at].item?))) else { return String::new() };
    let own = first(&[&node.n, &node.t]);
    let label = row_label(&o, item, Some(at)).into_iter().map(|k| if o.nodes[k].k == Kind::Text { &o.nodes[k].t } else { &o.nodes[k].n });
    let label: Vec<_> =
        label.filter(|t| !t.is_empty() && !own.contains(t.as_str()) && (own.is_empty() || !t.contains(own))).map(String::as_str).collect();
    cut(&label.join(", "), 60)
}

/// "Yes" says little. To what? To the question or the warning right before it, if that is about more than cookies.
fn asks(node: &Node, snap: &Snap) -> String {
    if !YES.is_match(&node.n).unwrap_or(false) {
        return String::new();
    }
    let mut near = Vec::new();
    let at = snap.nodes.iter().position(|n| n.i == node.i).unwrap_or(0);
    for n in snap.nodes[..at].iter().rev() {
        let text = first(&[&n.t, &n.n]);
        if n.k != Kind::Control && !text.is_empty() {
            near.push(text);
        }
        if near.len() == 6 || (n.k == Kind::Box && n.top) {
            break;
        }
    }
    let matters = |t: &&str| (t.ends_with('?') && risky(t).is_some()) || wants_person(t);
    near.into_iter().flat_map(sentences).filter(matters).collect::<Vec<_>>().join(" ")
}

fn sentences(text: &str) -> Vec<&str> {
    let mut from = 0;
    let mut all = Vec::new();
    for m in SENTENCE.find_iter(text) {
        // the sign at the end is one byte long and belongs to the sentence
        all.push(&text[from..=m.start()]);
        from = m.end();
    }
    all.push(&text[from..]);
    all
}

/// `parseFloat(text) || 2` seconds, 10 at most, in milliseconds
fn pause(text: &str) -> u64 {
    pattern!(NUMBER, r"^\s*([+-]?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?)", "i");
    let seconds = NUMBER.captures(text).and_then(|c| c[1].parse::<f64>().ok()).filter(|n| *n != 0.0).unwrap_or(2.0);
    (seconds * 1000.0).clamp(0.0, 10_000.0) as u64
}

/// An address without the part behind the #
fn bare(url: &str) -> &str {
    url.split('#').next().unwrap_or_default()
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

/// Where to aim with the mouse
struct Spot {
    x: f64,
    y: f64,
    /// what lies on top of it
    covered: String,
    /// where the mouse can go, so that a menu closes
    aside: Option<(f64, f64)>,
    disabled: bool,
}

/// A field as it is right now
struct Field {
    role: String,
    value: String,
    state: Vec<String>,
    kind: String,
    tag: String,
}

/// What came of a move of the hands. With a `why` it did not work.
#[derive(Default)]
struct Did {
    why: String,
    /// what was taken from a list
    chose: Option<String>,
    /// a field that has opened
    field: u32,
    /// what is in the list that has opened
    has: String,
}

fn did() -> Result<Did> {
    Ok(Did::default())
}

fn did_not(why: impl Into<String>) -> Result<Did> {
    Ok(Did { why: why.into(), ..Default::default() })
}

/// One command, and how things were before it
struct Turn<'a> {
    cmd: &'a Cmd,
    snap: &'a Arc<Snap>,
    from: Where,
    /// the last request before it
    calls: Option<String>,
}

impl Turn<'_> {
    /// It did not work.
    fn no(&self, aim: Option<&Aim>, why: &str) -> Outcome {
        let say = format!("{}: did not work, {why}", tell(self.cmd, &aim.map(name_of).unwrap_or_default()));
        Outcome {
            why: why.to_string(),
            say,
            snap: Arc::clone(self.snap),
            here: self.from.clone(),
            node: aim.map(|a| a.node.clone()),
            ..Default::default()
        }
    }

    /// Somebody has to say yes first.
    fn stopped(&self, aim: Option<&Aim>, why: &str) -> Outcome {
        Outcome { blocked: true, ..self.no(aim, why) }
    }
}

/// What a command points at, and how many others have the same text
struct Found {
    node: Node,
    twins: u32,
}

/// Finds what a command points at. Elements that were drawn anew get found again.
fn target(i: Option<u32>, quote: &str, snap: &Snap, aid: Aid<'_>) -> Result<Found, String> {
    let Some(i) = i.filter(|i| *i != 0) else {
        let hit = seek(&snap.nodes, quote, aid.chance, "");
        return hit
            .map(|h| Found { node: h.n.clone(), twins: h.twins })
            .ok_or_else(|| format!("the text \"{}\" is not on this page", cut(quote, 60)));
    };
    if let Some(n) = snap.nodes.iter().find(|n| n.i == i) {
        return Ok(Found { node: n.clone(), twins: 0 });
    }
    let Some(was) = aid.old.and_then(|old| old.nodes.iter().find(|n| n.i == i)) else {
        return Err(format!("there is no [{i}] on this page"));
    };
    let name = first(&[&was.n, &was.t]);
    let mut twins = snap.nodes.iter().filter(|n| n.k == was.k && n.r == was.r && first(&[&n.n, &n.t]) == name);
    match (twins.next(), twins.next()) {
        (Some(only), None) if !name.is_empty() => Ok(Found { node: only.clone(), twins: 0 }),
        _ => Err(format!("[{i}] {} is no longer on the page", plain_name(was))),
    }
}

/// What is new, what has gone, and which box was closed
fn compare(old: &Snap, next: &Snap) -> Outcome {
    let before = signs(old);
    // What was chosen in a list becomes the name of the box it belongs to. That is news, even if the choice still stands there under the same name.
    let called: HashMap<u32, &str> = old.nodes.iter().filter(|n| n.k == Kind::Control).map(|n| (n.i, n.n.as_str())).collect();
    let renamed = |n: &Node| n.k == Kind::Control && called.get(&n.i).is_some_and(|was| *was != n.n);
    let fresh: Vec<usize> = (0..next.nodes.len())
        .filter(|k| news(&next.nodes[*k]) && (!before.contains(&sign(&next.nodes[*k])) || renamed(&next.nodes[*k])))
        .collect();
    // A new row has a tick box of its own, even if it looks like the ones that were there.
    let mut more = Vec::new();
    if !fresh.is_empty() {
        let had: HashSet<u32> = old.nodes.iter().map(|n| n.i).collect();
        let o = outline(next);
        let rows: HashSet<usize> = fresh.iter().filter_map(|k| o.info[*k].item).collect();
        let belongs = |k: usize| {
            next.nodes[k].k == Kind::Control && !had.contains(&next.nodes[k].i) && o.info[k].item.is_some_and(|row| rows.contains(&row))
        };
        more = (0..next.nodes.len()).filter(|k| belongs(*k) && !fresh.contains(k)).map(|k| next.nodes[k].clone()).collect();
    }
    let (here, now): (HashSet<u32>, _) = (next.nodes.iter().map(|n| n.i).collect(), signs(next));
    let on_top = |n: &&Node| n.k == Kind::Box && n.top;
    Outcome {
        fresh: fresh.into_iter().map(|k| next.nodes[k].clone()).collect(),
        more,
        gone: old.nodes.iter().filter(|n| news(n) && !here.contains(&n.i) && !now.contains(&sign(n))).cloned().collect(),
        shut: old.nodes.iter().filter(on_top).find(|n| !next.nodes.iter().filter(on_top).any(|x| x.r == n.r && x.n == n.n)).cloned(),
        ..Default::default()
    }
}

/// A home-made list: what was there before it opened, and what is there now
struct List {
    had: HashSet<u32>,
    before: HashSet<String>,
    open: Arc<Snap>,
}

impl List {
    /// What the list has brought along, and which of it was meant
    fn pick(&self, node: u32, want: &str) -> (Option<Node>, Vec<&Node>) {
        let nodes = &self.open.nodes;
        let other = |n: &Node| n.i != 0 && n.k != Kind::Box && n.i != node;
        let option = |n: &Node| ["option", "menuitem", "menuitemradio", "treeitem", "gridcell"].contains(&n.r.as_str());
        let new: Vec<bool> = nodes.iter().map(|n| other(n) && (!self.before.contains(&sign(n)) || option(n))).collect();
        let ends = new.iter().position(|x| *x).zip(new.iter().rposition(|x| *x));
        // One of them can look like something that was there before: the choice of last time.
        let near = |k: usize| ends.is_some_and(|(a, b)| k + 1 >= a && k <= b + 1);
        let all: Vec<&Node> = (0..nodes.len())
            .filter(|k| new[*k] || (near(*k) && other(&nodes[*k]) && !self.had.contains(&nodes[*k].i)))
            .map(|k| &nodes[k])
            .collect();
        (seek(all.iter().copied(), want, None, "option").map(|hit| hit.n.clone()), all)
    }
}

pub struct Hands {
    pub page: Page,
    pub guard: Option<Arc<Guard>>,
}

impl Hands {
    pub fn new(page: Page, guard: Option<Arc<Guard>>) -> Hands {
        Hands { page, guard }
    }

    /// Reads the page, with secrets taken out.
    pub async fn look(&self) -> Result<Arc<Snap>> {
        let mut snap = self.page.index().await?;
        let Some(guard) = &self.guard else { return Ok(Arc::new(snap)) };
        // A page can send us on at any time, also while the AI is thinking. What must not be seen is not shown.
        if let Some(off) = guard.address(&snap.url) {
            let t = format!("This page is not shown, because {off}.");
            snap.lines = snap.lines.map(|_| vec![format!("- text: {t}")]);
            snap.nodes = vec![Node { k: Kind::Text, p: -1, t, ..Default::default() }];
            snap.title.clear();
        }
        guard.mask(&mut snap);
        self.page.call("answers", json!([true, guard.held()])).await?;
        Ok(Arc::new(snap))
    }

    async fn check(&self, cmd: &Cmd, aim: Option<&Aim>, from: &Where) -> Option<String> {
        self.guard.as_ref()?.check(cmd, aim, from).await
    }

    /// Carries out one command. `snap` is the page as last read. What does not work is an `Outcome` too, an error means that the page or the browser is gone.
    pub async fn act(&self, cmd: &Cmd, snap: &Arc<Snap>, aid: Aid<'_>) -> Result<Outcome> {
        let page = &self.page;
        let t = Turn { cmd, snap, from: page.here().await?, calls: page.requests().pop().map(|r| r.id) };
        if let Some(why) = self.check(cmd, None, &t.from).await {
            return Ok(t.stopped(None, &why));
        }
        let value = cmd.value.as_deref().unwrap_or_default();
        match cmd.verb {
            Verb::Open => {
                let opened = async { page.goto(&lead(value, &t.from.url)?).await };
                if let Err(e) = opened.await {
                    let snap = self.look().await?;
                    return Ok(Outcome { snap, here: page.here().await?, ..t.no(None, &e.text) });
                }
            }
            Verb::Back => page.history(-1).await?,
            Verb::Forward => page.history(1).await?,
            Verb::Reload => drop(page.goto(&t.from.url).await?),
            Verb::Wait => page.rest(pause(value)).await?,
            Verb::Scroll => self.scroll(value).await?,
            Verb::Press => {
                if let Some(why) = self.may_press(&t, value).await {
                    return Ok(t.stopped(None, &why));
                }
                page.call("mark", json!([])).await?;
                page.press(value).await?;
            }
            Verb::Read => {
                let found = passages(snap, value, 900.0, "");
                return Ok(Outcome {
                    ok: true,
                    say: tell(cmd, ""),
                    text: Some(found),
                    snap: Arc::clone(snap),
                    here: t.from,
                    ..Default::default()
                });
            }
            _ => return self.touch(t, aid).await,
        }
        let calm = matches!(cmd.verb, Verb::Open | Verb::Back | Verb::Forward | Verb::Reload);
        let done = self.end(&t, calm, Did::default()).await?;
        Ok(self.report(cmd, done, None, 0))
    }

    async fn scroll(&self, value: &str) -> Result<()> {
        pattern!(UP, "up|top", "i");
        pattern!(FAR, "bottom|end", "i");
        let way = if FAR.is_match(value) { 100 } else { 1 - 2 * i32::from(UP.is_match(value)) };
        self.page.call("mark", json!([])).await?;
        let turn = "(dir) => { const h = innerHeight * 0.85 * dir; window.scrollBy(0, h); window.dispatchEvent(new Event('scroll')); }";
        self.page.eval_with(turn, json!([way])).await?;
        Ok(())
    }

    /// May this key be pressed? What counts is what it does: Enter can send a form.
    async fn may_press(&self, t: &Turn<'_>, key: &str) -> Option<String> {
        pattern!(ENTER, r"(^|\+)(enter|return)$", "i");
        self.guard.as_ref()?;
        let submit = self.page.call("pressing", json!([key])).await.unwrap_or_default();
        let field = self.active().await.unwrap_or_default();
        let node = t.snap.nodes.iter().find(|n| field != 0 && n.i == field).cloned().unwrap_or_default();
        let cmd = Cmd { enter: ENTER.is_match(key), ..t.cmd.clone() };
        self.check(&cmd, Some(&Aim { node, submit: text(&submit).to_string(), ..Default::default() }), &t.from).await
    }

    /// The commands that are about one thing on the page
    async fn touch(&self, t: Turn<'_>, aid: Aid<'_>) -> Result<Outcome> {
        let (page, cmd, snap) = (&self.page, t.cmd, t.snap);
        let value = cmd.value.as_deref().unwrap_or_default();
        let (node, twins) = match target(cmd.i, cmd.text.as_deref().unwrap_or_default(), snap, aid) {
            Ok(found) => (found.node, found.twins),
            Err(why) => return Ok(t.no(None, &why)),
        };
        let mut aim = Aim { whose: whose(&node, snap), asks: asks(&node, snap), node, ..Default::default() };
        let i = aim.node.i;
        if cmd.enter && self.guard.is_some() {
            aim.submit = text(&page.call("submitName", json!([i])).await.unwrap_or_default()).to_string();
        }
        if aim.node.r == "link" && self.guard.is_some() {
            aim.goes = page.call("goes", json!([i])).await.ok().and_then(|url| url.as_str().map(str::to_string));
        }
        if let Some(why) = self.check(cmd, Some(&aim), &t.from).await {
            return Ok(t.stopped(Some(&aim), &why));
        }
        let print = self.fingerprint(&aim.node).await;
        let mut to = None;
        let node = &aim.node;
        let r = match cmd.verb {
            Verb::Click | Verb::Doubleclick => self.click(node, cmd.verb == Verb::Doubleclick).await?,
            Verb::Hover => self.hover(i).await?,
            Verb::Type => {
                let filled = self.guard.as_ref().map_or_else(|| value.to_string(), |g| g.fill(value));
                self.write(node, &filled, cmd.enter, snap).await?
            }
            Verb::Select => self.select(node, value, Some(snap), false).await?,
            Verb::Drag => {
                let at = cmd.to.clone().unwrap_or_default();
                match target(at.i, at.text.as_deref().unwrap_or_default(), snap, aid) {
                    Ok(found) => {
                        to = self.fingerprint(&found.node).await.map(|p| Print { text: String::new(), ..p });
                        self.drag(i, found.node.i).await?
                    }
                    Err(why) => return Ok(t.no(Some(&aim), &why)),
                }
            }
            Verb::Upload => self.upload(i, value).await?,
            _ => return Ok(t.no(Some(&aim), &format!("I do not know how to {}", cmd.verb.as_str()))),
        };
        if !r.why.is_empty() {
            let here = page.here().await?;
            let moved = bare(&here.url) != bare(&t.from.url);
            return Ok(Outcome { snap: self.look().await?, here, moved, ..t.no(Some(&aim), &r.why) });
        }
        let mut done = self.end(&t, false, r).await?;
        // The page asked "Delete this for good?" and got a no. Now a person may say yes.
        if let (Some(m), Some(guard)) = (done.said.iter().find(|m| m.held).cloned(), &self.guard) {
            let q = Question {
                what: format!("answer yes to \"{}\"", cut(&m.text, 100)),
                why: guard::why(&m.text).to_string(),
                url: t.from.url.clone(),
            };
            if let Some(why) = guard.may(q).await {
                return Ok(Outcome {
                    snap: done.snap,
                    ..t.stopped(Some(&aim), &format!("the page asked \"{}\"; {why}", cut(&m.text, 120)))
                });
            }
            page.call("answers", json!([true, ""])).await?;
            self.click(&aim.node, cmd.verb == Verb::Doubleclick).await?;
            done = self.end(&t, false, Did::default()).await?;
        }
        (done.print, done.to) = (print, to);
        Ok(self.report(cmd, done, Some(&aim), twins))
    }

    /// Facts that let the same thing be found again on another day
    async fn fingerprint(&self, node: &Node) -> Option<Print> {
        let print: Print = self.page.ask("fingerprint", json!([node.i])).await.ok()??;
        let text = if node.k == Kind::Text { cut(&node.t, 160) } else { String::new() };
        Some(Print { kind: node.k, text, ..print })
    }

    /// Looks what has become of the page.
    async fn end(&self, t: &Turn<'_>, calm: bool, r: Did) -> Result<Outcome> {
        let page = &self.page;
        if !calm {
            page.settle(Settle::default()).await?;
        }
        let here = page.here().await?;
        let said = page.ask("said", json!([])).await.ok().flatten().unwrap_or_default();
        let next = self.look().await?;
        let moved = bare(&here.url) != bare(&t.from.url) || next.title != t.snap.title;
        let requests = page.requests();
        let from = t.calls.as_ref().and_then(|id| requests.iter().position(|r| r.id == *id)).map_or(0, |at| at + 1);
        let bad = requests[from..].iter().rfind(|r| r.status.is_some_and(|s| s >= 400)).cloned();
        let seen = if moved { Outcome::default() } else { compare(t.snap, &next) };
        Ok(Outcome { ok: true, moved, here, said, snap: next, chose: r.chose, bad, ..seen })
    }

    async fn active(&self) -> Result<u32> {
        Ok(self.page.ask("active", json!([])).await?.unwrap_or_default())
    }

    async fn field(&self, i: u32) -> Result<Option<Field>> {
        let v = self.page.call("read", json!([i])).await?;
        let get = |name: &str| text(&v[name]).to_string();
        let state = v["state"].as_array().into_iter().flatten().map(|s| text(s).to_string()).collect();
        Ok((!v.is_null()).then(|| Field { role: get("role"), value: get("value"), state, kind: get("type"), tag: get("tag") }))
    }

    async fn point(&self, i: u32) -> Result<Option<Spot>> {
        let v = self.page.call("point", json!([i])).await?;
        let number = |v: &Value| v.as_f64().unwrap_or_default();
        let aside = v["aside"].as_array().map(|_| (number(&v["aside"][0]), number(&v["aside"][1])));
        let spot = Spot {
            x: number(&v["x"]),
            y: number(&v["y"]),
            covered: text(&v["covered"]).to_string(),
            aside,
            disabled: v["disabled"] == true,
        };
        Ok((!v.is_null() && v["gone"] != true).then_some(spot))
    }

    /// Where to aim. A menu that is only open because the mouse is on it may lie on top. Then the mouse goes away first, as anybody would do.
    async fn aim(&self, i: u32) -> Result<Option<Spot>> {
        let mut at = self.point(i).await?;
        let Some((x, y)) = at.as_ref().and_then(|at| at.aside) else { return Ok(at) };
        self.page.point_at(x, y).await?;
        for k in 0..10 {
            if at.as_ref().is_none_or(|at| at.covered.is_empty()) {
                break;
            }
            if k > 0 {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            at = self.point(i).await?;
        }
        Ok(at)
    }

    async fn click(&self, node: &Node, double: bool) -> Result<Did> {
        let page = &self.page;
        if node.hov != 0 {
            self.hover(node.hov).await?;
        }
        let Some(mut at) = self.aim(node.i).await? else { return did_not("it is no longer there") };
        if at.disabled {
            return did_not("it is switched off right now");
        }
        page.call("mark", json!([node.i])).await?;
        if !at.covered.is_empty() {
            let why = self.shut(node.i, &at).await?;
            if !why.is_empty() {
                return did_not(why);
            }
        }
        // In a sealed page the thing itself is pressed, and not what lies under the mouse: that may be a locked part of the
        // thing, and a link in there could open a window that nobody watches.
        if page.sealed() || !at.covered.is_empty() {
            if at.covered.is_empty() {
                page.point_at(at.x, at.y).await?;
            }
            page.call("poke", json!([node.i, double, page.sealed()])).await?;
            return did();
        }
        // Under the mouse things can move: a row shows its delete button, and everything else makes room.
        for _ in 0..3 {
            page.point_at(at.x, at.y).await?;
            match self.point(node.i).await {
                Ok(Some(now)) if now.covered.is_empty() && ((now.x - at.x).abs() >= 2.0 || (now.y - at.y).abs() >= 2.0) => at = now,
                _ => break,
            }
        }
        page.click_with(at.x, at.y, Press { double, ..Default::default() }).await?;
        // If the page is gone or changing, the click clearly arrived.
        if page.call("landed", json!([])).await.is_ok_and(|landed| landed == false) {
            let _ = page.call("poke", json!([node.i, double])).await;
        }
        did()
    }

    /// Something lies on top. A person could not get to it either, unless it is only decoration.
    async fn shut(&self, i: u32, at: &Spot) -> Result<String> {
        let now = self.look().await?;
        let o = outline(&now);
        let above = o.nodes.iter().position(|n| n.i == i).is_some_and(|k| o.info[k].top);
        Ok(match o.nodes.iter().find(|n| n.k == Kind::Box && n.top) {
            Some(top) if !above => format!(
                "\"{}\" lies on top of it; deal with that first",
                if top.n.is_empty() { at.covered.clone() } else { cut(&top.n, 40) }
            ),
            _ => String::new(),
        })
    }

    /// Gives a file of this computer to the upload field with the number `i`.
    async fn upload(&self, i: u32, path: &str) -> Result<Did> {
        pattern!(FULL, r"^([\\/~]|[a-z]:)", "i");
        let file = file_of(path);
        if !file.exists() {
            let whence = if FULL.is_match(path) { "" } else { " in the folder where this program was started" };
            return did_not(format!("there is no file {path}{whence}"));
        }
        match self.page.set_files(i, &[file.to_string_lossy().into_owned()]).await {
            Ok(()) => did(),
            Err(e) => did_not(e.text),
        }
    }

    async fn hover(&self, i: u32) -> Result<Did> {
        let page = &self.page;
        page.call("mark", json!([])).await?;
        for _ in 0..3 {
            let Some(at) = self.aim(i).await? else { return did_not("it is no longer there") };
            if !at.covered.is_empty() {
                let why = self.shut(i, &at).await?;
                if !why.is_empty() {
                    return did_not(why);
                }
                break;
            }
            page.point_at(at.x, at.y).await?;
            if page.call("pointed", json!([i])).await.map_or(true, |on| on != false) {
                return did();
            }
        }
        let _ = page.call("float", json!([i])).await;
        did()
    }

    /// Types into a field.
    async fn write(&self, node: &Node, text: &str, enter: bool, snap: &Arc<Snap>) -> Result<Did> {
        pattern!(DATED, "date|calendar", "i");
        let page = &self.page;
        let mut i = node.i;
        let Some(mut now) = self.field(i).await? else { return did_not("it is no longer there") };
        let is = |state: &str| now.state.iter().any(|s| s == state);
        if is("disabled") {
            return did_not("the field is switched off right now");
        }
        if is("read-only") && !DATED.is_match(&format!("{} {}", node.n, node.x)) {
            return did_not("the field cannot be typed into; click it and choose instead");
        }
        if now.tag == "select" {
            return self.select(node, text, None, false).await;
        }
        if now.kind == "file" {
            return self.upload(i, text).await;
        }
        if now.kind == "checkbox" || now.kind == "radio" {
            return did_not("it is a tick box, click it instead");
        }
        if !FIELD.contains(&now.role.as_str()) && now.role != "combobox" {
            // Many "fields" are buttons that open the real one, or a list to choose from.
            let r = self.select(node, text, Some(snap), true).await?;
            if r.field == 0 && r.why.is_empty() {
                return Ok(r);
            }
            if r.field == 0 {
                let role = first(&[&now.role, "plain text"]);
                let then =
                    if r.has.is_empty() { "Clicking it opened no field".to_string() } else { format!("Clicking it showed: {}", r.has) };
                return did_not(format!("it is a {role}, not a field. {then}"));
            }
            i = r.field;
            now = self.field(i).await?.ok_or_else(|| Error::new("it is no longer there"))?;
        }
        let why = if ["date", "time", "datetime", "month", "week", "color", "slider"].contains(&now.role.as_str()) {
            self.set(i, &now.role, text).await?
        } else {
            self.fill(i, text).await?
        };
        if !why.is_empty() {
            return did_not(why);
        }
        if enter {
            page.settle(Settle { timeout: 1500, ..Default::default() }).await?;
            page.call("mark", json!([])).await?;
            page.call("focus", json!([i, false])).await?;
            page.press("Enter").await?;
        }
        did()
    }

    /// Dates, colors and the like are not typed but set.
    async fn set(&self, i: u32, role: &str, text: &str) -> Result<String> {
        let dated = if ["date", "time", "datetime", "month"].contains(&role) { date_value(role, text) } else { String::new() };
        self.page.call("mark", json!([])).await?;
        let got = self.page.call("setValue", json!([i, first(&[&dated, text])])).await?;
        if !self::text(&got["value"]).is_empty() {
            return Ok(String::new());
        }
        let wants = match role {
            "date" => "a date like 2027-06-14",
            "time" => "a time like 15:30",
            "datetime" => "a date and time like 2027-06-14T15:30",
            "month" => "a month like 2027-06",
            "color" => "a color like #ff0000",
            _ => "a number",
        };
        Ok(format!("the field did not take \"{text}\"; it wants {wants}"))
    }

    async fn fill(&self, i: u32, text: &str) -> Result<String> {
        let page = &self.page;
        page.call("mark", json!([])).await?;
        page.call("focus", json!([i, true])).await?;
        if text.is_empty() {
            page.press("Backspace").await?
        } else {
            page.insert(text).await?
        }
        let Some(mut got) = self.field(i).await.ok().flatten().map(|f| f.value) else { return Ok(String::new()) };
        if same(&got, text) || alike(&got, text) {
            return Ok(String::new());
        }
        // Some fields only listen to single keys, some only to their framework.
        if got.is_empty() && js::len(text) <= 80 {
            page.call("focus", json!([i, true])).await?;
            page.type_slow(text).await?;
            got = self.field(i).await?.map(|f| f.value).unwrap_or_default();
        }
        if !alike(&got, text) && !alike(&got, js::slice(text, 0, js::len(&got).max(1))) {
            page.call("setValue", json!([i, text])).await?;
            got = self.field(i).await?.map(|f| f.value).unwrap_or_default();
        }
        Ok(if got.is_empty() && !text.is_empty() { "the field stayed empty".to_string() } else { String::new() })
    }

    /// Chooses from a list. With `typing` somebody took it for a field, and a real field that opens is just as good.
    async fn select(&self, node: &Node, want: &str, snap: Option<&Arc<Snap>>, typing: bool) -> Result<Did> {
        let page = &self.page;
        let Some(now) = self.field(node.i).await? else { return did_not("it is no longer there") };
        if now.tag == "select" {
            return self.choose(node.i, &now, want).await;
        }
        if ["radio", "checkbox", "option", "menuitemradio", "tab"].contains(&now.role.as_str()) {
            return self.click(node, false).await;
        }
        // A home-made list: open it, then click the option that fits.
        let snap = match snap {
            Some(snap) => Arc::clone(snap),
            None => self.look().await?,
        };
        let is_open = now.state.iter().any(|s| s == "open");
        let mut list = match self.unfold(node, want, &snap, is_open).await? {
            Ok(list) => list,
            Err(r) => return Ok(r),
        };
        let mut hit = list.pick(node.i, want).0;
        let field = if hit.is_none() || typing { self.active().await? } else { 0 };
        if typing && field != 0 {
            return Ok(Did { field, ..Default::default() });
        }
        if hit.is_none() && field != 0 {
            // Long lists often have a search field of their own.
            page.call("mark", json!([])).await?;
            page.call("focus", json!([field, true])).await?;
            page.insert(want).await?;
            page.settle(Settle { timeout: 3000, ..Default::default() }).await?;
            list.open = self.look().await?;
            hit = list.pick(node.i, want).0;
        }
        let Some(hit) = hit else {
            let (_, new) = list.pick(node.i, want);
            let has: Vec<_> = new.into_iter().filter(|n| n.k == Kind::Control || !n.t.is_empty()).take(20).map(plain_name).collect();
            let has = has.join(" | ");
            let why =
                if has.is_empty() { "no list opened".to_string() } else { format!("the list opened but has no \"{want}\". It has: {has}") };
            return Ok(Did { why, has, ..Default::default() });
        };
        let r = self.click(&hit, false).await?;
        Ok(if r.why.is_empty() { Did { chose: Some(plain_name(&hit)), ..Default::default() } } else { r })
    }

    /// A list that the browser itself knows
    async fn choose(&self, i: u32, now: &Field, want: &str) -> Result<Did> {
        if now.state.iter().any(|s| s == "disabled") {
            return did_not("the list is switched off right now");
        }
        self.page.call("mark", json!([])).await?;
        let r = self.page.call("choose", json!([i, want])).await?;
        let wrong = text(&r["error"]);
        if wrong.is_empty() {
            return Ok(Did { chose: Some(text(&r["value"]).to_string()), ..Default::default() });
        }
        let has: Vec<_> = r["options"].as_array().into_iter().flatten().take(25).map(text).collect();
        did_not(format!("{wrong}. It has: {}", has.join(" | ")))
    }

    /// Opens a home-made list, or says why that did not work.
    async fn unfold(&self, node: &Node, want: &str, snap: &Snap, is_open: bool) -> Result<Result<List, Did>> {
        let ids = |s: &Snap| s.nodes.iter().map(|n| n.i).collect::<HashSet<_>>();
        let (mut had, mut before) = (ids(snap), signs(snap));
        if is_open {
            return Ok(Ok(List { had, before, open: self.look().await? }));
        }
        let (r, mut open) = self.push(node).await?;
        if !r.why.is_empty() {
            return Ok(Err(r));
        }
        // It was open already, and the click has closed it.
        let left = ids(&open);
        let shut: Vec<_> = snap.nodes.iter().filter(|n| n.i != 0 && !left.contains(&n.i)).collect();
        let after = snap.nodes.iter().position(|n| n.i == node.i).map_or(0, |k| k + 1);
        let next = snap.nodes[after..].iter().find(|n| n.i != 0);
        let next_shut = next.is_some_and(|next| !left.contains(&next.i));
        let same = left.contains(&node.i) && !open.nodes.iter().any(|n| n.i != 0 && !had.contains(&n.i));
        if seek(shut.iter().copied(), want, None, "option").is_some() || (next_shut && same) {
            (had, before) = (left, signs(&open));
            open = self.push(node).await?.1;
        }
        Ok(Ok(List { had, before, open }))
    }

    /// Clicks and looks what has opened.
    async fn push(&self, node: &Node) -> Result<(Did, Arc<Snap>)> {
        let r = self.click(node, false).await?;
        self.page.settle(Settle { timeout: 3000, ..Default::default() }).await?;
        Ok((r, self.look().await?))
    }

    async fn drag(&self, a: u32, b: u32) -> Result<Did> {
        self.page.call("mark", json!([])).await?;
        if self.page.call("carry", json!([a, b])).await? == true {
            return did();
        }
        let (from, to) = (self.point(a).await?, self.point(b).await?);
        match from.zip(to).filter(|(from, to)| from.x != 0.0 && to.x != 0.0) {
            Some((from, to)) => self.page.drag((from.x, from.y), (to.x, to.y)).await?,
            None => return did_not("one of the two is no longer there"),
        }
        did()
    }

    /// Puts the outcome into one short sentence.
    fn report(&self, cmd: &Cmd, mut r: Outcome, aim: Option<&Aim>, twins: u32) -> Outcome {
        r.node = aim.map(|a| a.node.clone());
        let mut bits = Vec::new();
        let value = cmd.value.as_deref().unwrap_or_default();
        if let Some(chose) = r.chose.as_deref().filter(|c| !c.is_empty() && !alike(c, value)) {
            bits.push(format!("took \"{}\"", cut(chose, 50)));
        }
        for m in &r.said {
            let words = self.guard.as_ref().map_or_else(|| m.text.clone(), |g| g.mark(&g.hide(&m.text)));
            let then =
                if m.kind == "confirm" { format!(" and was answered {}", if m.answer { "yes" } else { "no" }) } else { String::new() };
            bits.push(format!("the page said: \"{}\"{then}", cut(&words, 160)));
        }
        if !r.here.wall.is_empty() {
            bits.push(format!("the site asks to prove you are human ({})", r.here.wall));
        }
        if r.moved {
            let wrong = r.here.status.filter(|s| *s >= 400).map(|s| format!(", which is an error page ({s})")).unwrap_or_default();
            bits.push(format!("now on \"{}\"{wrong}", cut(first(&[&r.snap.title, &r.here.url]), 80)));
        } else {
            changes(cmd, &r, &mut bits);
            let moves = matches!(cmd.verb, Verb::Click | Verb::Doubleclick | Verb::Press | Verb::Drag);
            // A click into a field only puts the cursor there, which is all it should do.
            let cursor = cmd.verb == Verb::Click && r.node.as_ref().is_some_and(|n| FIELD.contains(&n.r.as_str()));
            if bits.is_empty() && r.fresh.is_empty() && moves && !cursor {
                bits.push("nothing on the page changed".to_string());
                r.idle = true;
            }
        }
        if let Some(bad) = &r.bad {
            bits.push(format!(
                "the site answered {} to {} {}",
                bad.status.unwrap_or_default(),
                bad.method,
                cut(&SITE.replace(&bad.url, ""), 50)
            ));
        }
        if twins > 0 && cmd.text.as_ref().is_some_and(|t| !t.is_empty()) {
            bits.push(format!("there are {} things with that text", twins + 1));
        }
        let what = tell(cmd, &aim.map(name_of).unwrap_or_default());
        r.say = if bits.is_empty() { what } else { format!("{what} → {}", bits.join("; ")) };
        r
    }
}

/// What has changed on a page that is still the same one
fn changes(cmd: &Cmd, r: &Outcome, bits: &mut Vec<String>) {
    let states = |n: &Node| n.s.iter().filter(|s| *s != "focused" && *s != "required").map(String::as_str).collect::<Vec<_>>().join(", ");
    let own = r.node.as_ref().map_or(0, |n| n.i);
    if let Some((was, now)) = r.node.as_ref().and_then(|was| Some((was, r.snap.nodes.iter().find(|n| n.i == was.i)?))) {
        let (before, after) = (states(was), states(now));
        if before != after {
            bits.push(if after.is_empty() { format!("it is no longer {before}") } else { format!("it is now {after}") });
        }
        if cmd.verb == Verb::Type && !now.v.is_empty() && !alike(&now.v, cmd.value.as_deref().unwrap_or_default()) {
            bits.push(format!("the field now says \"{}\"", cut(&now.v, 60)));
        }
    }
    let texts: Vec<_> = r.fresh.iter().filter(|n| n.k == Kind::Text).collect();
    let alert =
        |n: &Node| usize::try_from(n.p).ok().and_then(|p| r.snap.nodes.get(p)).is_some_and(|box_| box_.r == "alert" || box_.r == "status");
    let alerts: Vec<_> = texts.iter().filter(|n| alert(n)).map(|n| n.t.as_str()).collect();
    if !alerts.is_empty() {
        bits.push(format!("message: \"{}\"", cut(&alerts.join(" "), 160)));
    }
    let other: Vec<_> = r.fresh.iter().filter(|n| n.k == Kind::Control && n.i != own).collect();
    if !other.is_empty() {
        let head = if other.len() == 1 { "new".to_string() } else { format!("{} new things", other.len()) };
        let some: Vec<_> = other.iter().take(5).map(|n| line(n, 30, None)).collect();
        bits.push(format!("{head}: {}{}", some.join(" · "), if other.len() > 5 { " …" } else { "" }));
    } else if !texts.is_empty() && alerts.is_empty() {
        bits.push(format!("new text: \"{}\"", cut(&texts.iter().map(|n| n.t.as_str()).collect::<Vec<_>>().join(" "), 100)));
    }
    if let Some(shut) = &r.shut {
        let name = if shut.n.is_empty() { "the box on top".to_string() } else { format!("\"{}\"", cut(&shut.n, 40)) };
        bits.push(format!("{name} is closed"));
    } else if !r.gone.is_empty() && other.is_empty() {
        let names: Vec<_> = r.gone.iter().map(|n| first(&[&n.n, &n.t])).filter(|t| !t.is_empty()).take(3).collect();
        let more = if r.gone.len() > 3 { format!(" and {} more", r.gone.len() - 3) } else { String::new() };
        bits.push(format!("gone: \"{}\"{more}", cut(&names.join("\", \""), 80)));
    }
}
