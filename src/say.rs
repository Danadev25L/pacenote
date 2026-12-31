//! The small language the AI answers in: one command per line, such as
//!
//! ```text
//! type 13 Lisbon
//! click 14
//! next: list of flights, cheapest
//! ```
//!
//! Plain lines cost fewer tokens than JSON and even small models get them right.

use crate::js;
use crate::types::{Cmd, Target, Verb};
use regex::Regex;
use std::sync::LazyLock;

/// The commands that make sense for one single action on a recorded page, and the first part of `RULES`.
macro_rules! act {
    () => {
        r#"click 12
type 13 the text         replaces what is in the field; add +enter at the end to press Enter after it
select 14 the option
press Escape             any key or chord, such as Control+A
click "June 14"          things without a number are clicked by quoting their text"#
    };
}

/// All commands, as the AI is told about them.
pub const RULES: &str = concat!(
    "Commands, one per line:\n",
    act!(),
    r"
hover 12                 also: doubleclick 12, drag 15 to 16, upload 17 /path/file.png
find <words>             the notes show only part of a big page; this searches all of it
read <question>          gives you the text of the page that is about your question
scroll down              also: scroll up, back, forward, reload, wait
open https://..."
);

/// The commands that make sense for one single action on a recorded page.
pub const RULES_ONE: &str = concat!("Commands:\n", act!());

/// What the AI wants to do.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// `do` in version 1
    pub cmds: Vec<Cmd>,
    /// what it wants to see of the next page
    pub next: String,
    pub note: String,
}

type Pattern = LazyLock<Regex>;

fn verb_of(word: &str) -> Option<Verb> {
    Some(match word {
        "click" | "tap" | "check" | "uncheck" => Verb::Click,
        "doubleclick" | "dblclick" => Verb::Doubleclick,
        "hover" => Verb::Hover,
        "type" | "fill" | "enter" | "write" => Verb::Type,
        "select" | "choose" => Verb::Select,
        "press" | "key" => Verb::Press,
        "scroll" => Verb::Scroll,
        "back" => Verb::Back,
        "forward" => Verb::Forward,
        "reload" => Verb::Reload,
        "wait" => Verb::Wait,
        "open" | "goto" | "navigate" => Verb::Open,
        "find" | "search" => Verb::Find,
        "read" => Verb::Read,
        "drag" => Verb::Drag,
        "upload" => Verb::Upload,
        "done" => Verb::Done,
        "fail" => Verb::Fail,
        "ask" => Verb::Ask,
        "note" => Verb::Note,
        _ => return None,
    })
}

fn unquote(s: &str) -> String {
    let s = js::trim(s);
    let inside = s.strip_prefix(['"', '\'', '“', '‘']).and_then(|s| s.strip_suffix(['"', '\'', '”', '’']));
    inside.unwrap_or(s).to_string()
}

/// Reads a target: a number like 12, [12] or e12, or a quoted text. Gives what is left of the line too.
fn target(rest: &str) -> (Option<Target>, &str) {
    static NUMBER: Pattern = LazyLock::new(|| js::re(r"^\[?(?:ref=|#|e)?(\d+)\]?[\s:,]*", ""));
    static QUOTE: Pattern = LazyLock::new(|| js::re(r#"^["“'‘](.+?)["”'’](?:\s+|$)"#, ""));
    if let Some(m) = NUMBER.captures(rest) {
        // A number that is too large belongs to nothing on the page either.
        return (Some(Target { i: Some(m[1].parse().unwrap_or(u32::MAX)), text: None }), &rest[m[0].len()..]);
    }
    if let Some(m) = QUOTE.captures(rest) {
        return (Some(Target { i: None, text: Some(m[1].to_string()) }), &rest[m[0].len()..]);
    }
    (None, rest)
}

/// Adds a sentence to the note.
fn add(note: &mut String, text: &str) {
    if !note.is_empty() {
        note.push(' ');
    }
    note.push_str(text);
}

/// Reads the commands out of what an AI has written.
pub fn parse(answer: &str) -> Plan {
    static FENCE: Pattern = LazyLock::new(|| js::re(r"```\w*", ""));
    static BULLET: Pattern = LazyLock::new(|| js::re(r"^(?:[-*•]|\d+[.)])\s+", ""));
    static LABEL: Pattern = LazyLock::new(|| js::re(r"^(next|note|why|plan|think)\s*:\s*(.*)$", "i"));
    static BEHIND: Pattern = LazyLock::new(|| js::re(r"^\s*(next|note)\s*:", "i"));
    let text = FENCE.replace_all(answer, "");
    let lines: Vec<&str> = text.split('\n').collect();
    let mut plan = Plan::default();
    // For each command: is it perhaps only a sentence?
    let mut prose = Vec::new();
    let mut plain = false;
    let mut at = 0;
    while at < lines.len() {
        let raw = BULLET.replace(js::trim(lines[at]), "");
        let raw = raw.strip_prefix('`').unwrap_or(&raw);
        let raw = raw.strip_suffix('`').unwrap_or(raw);
        at += 1;
        if let Some(m) = LABEL.captures(raw) {
            if m[1].eq_ignore_ascii_case("next") {
                plan.next = m[2].to_string()
            } else {
                add(&mut plan.note, &m[2])
            }
            continue;
        }
        let cmd = match order(raw) {
            None => continue,
            Some((Verb::Note, rest)) => {
                add(&mut plan.note, rest);
                continue;
            }
            // The last answer may run over several lines.
            Some((verb @ (Verb::Done | Verb::Fail | Verb::Ask), rest)) => {
                let more = lines[at..].iter().take_while(|l| !BEHIND.is_match(l)).count();
                let all = [&[rest], &lines[at..at + more]].concat().join("\n");
                at += more;
                Some(Cmd { value: Some(js::trim(&all).to_string()), ..Cmd::new(verb) })
            }
            Some((verb, rest)) => command(verb, rest),
        };
        let Some(cmd) = cmd else { continue };
        let sentence = cmd.i.is_none() && raw.starts_with(|c: char| c.is_ascii_uppercase());
        plain |= raw.starts_with(|c: char| c.is_ascii_lowercase());
        prose.push(sentence);
        plan.cmds.push(cmd);
    }
    // "Search the shop for shoes." next to real commands is a sentence about them, not a command.
    if plain {
        let mut prose = prose.into_iter();
        plan.cmds.retain(|_| !prose.next().unwrap_or(false));
    }
    plan
}

/// The verb of a line, and what stands behind it. The AI may also write it like a function: `click(12)`.
fn order(raw: &str) -> Option<(Verb, &str)> {
    static LINE: Pattern = LazyLock::new(|| js::re(r"^([a-z]+(?:[ _-]click)?)\b[:(]?\s*([\s\S]*?)\)?$", "i"));
    let m = LINE.captures(raw)?;
    let word = &m[1];
    let verb = verb_of(&word.to_ascii_lowercase().replace([' ', '_', '-'], ""))?;
    let behind = &raw[word.len()..];
    // A bracket at the end belongs to the text, unless one stands behind the verb.
    let own = raw.ends_with(')') && !behind.starts_with('(');
    let rest = if own { behind.trim_start_matches(|c| c == ':' || js::is_space(c)) } else { m.get(2)?.as_str() };
    Some((verb, rest))
}

/// One command, or nothing if it is not clear what it is about.
fn command(verb: Verb, rest: &str) -> Option<Cmd> {
    static TURNED: Pattern =
        LazyLock::new(|| js::re(r#"^["“']?([\s\S]+?)["”']?\s+(?:in(?:to)?|on|from|for)\s+(\[?e?\d+\]?|["“].+["”])\s*$"#, ""));
    static REVERSED: Pattern = LazyLock::new(|| js::re(r#"^(?:in(?:to)?|on|from|for)\s+(\[?e?\d+\]?|["“].+["”])\s*$"#, ""));
    static TO: Pattern = LazyLock::new(|| js::re(r"^(to|onto|->)\s+", "i"));
    static WITH: Pattern = LazyLock::new(|| js::re(r"^(=|:|->|with|to)\s+", "i"));
    static ENTER: Pattern = LazyLock::new(|| js::re(r"\s*\+\s*enter\s*$", "i"));
    let mut cmd = Cmd::new(verb);
    match verb {
        Verb::Back | Verb::Forward | Verb::Reload => return Some(cmd),
        Verb::Find | Verb::Read | Verb::Open | Verb::Press | Verb::Scroll | Verb::Wait => {
            cmd.value = Some(unquote(rest));
            return Some(cmd);
        }
        _ => {}
    }
    let (mut on, rest) = target(rest);
    let mut rest = rest.to_string();
    // "type Lisbon into 13" is understood as well.
    if let Some(m) = TURNED.captures(&rest.clone()).filter(|_| on.is_none()) {
        on = target(&m[2]).0;
        rest = m[1].to_string();
    }
    if let Some(text) = on.as_ref().and_then(|t| t.text.clone()).filter(|t| !t.is_empty())
        && let Some(m) = REVERSED.captures(&rest)
    {
        on = target(&m[1]).0;
        rest = text;
    }
    if on.is_none() && verb == Verb::Click && !rest.is_empty() {
        on = Some(Target { i: None, text: Some(unquote(&rest)) });
    }
    let on = on?;
    (cmd.i, cmd.text) = (on.i, on.text);
    if verb == Verb::Drag {
        cmd.to = Some(target(&TO.replace(&rest, "")).0?);
    } else if matches!(verb, Verb::Type | Verb::Select | Verb::Upload) {
        if let Some(m) = ENTER.find(&rest).filter(|_| verb == Verb::Type) {
            cmd.enter = true;
            rest.truncate(m.start());
        }
        cmd.value = Some(unquote(&WITH.replace(&rest, "")));
    }
    Some(cmd)
}

/// The other way round: a command as a short line for the history. `name` is what the thing is called, if that is known.
pub fn tell(c: &Cmd, name: &str) -> String {
    let (text, value) = (c.text.as_deref().unwrap_or(""), c.value.as_deref().unwrap_or(""));
    let on = match (if name.is_empty() { text } else { name }, c.i) {
        ("", None | Some(0)) => String::new(),
        ("", Some(i)) => format!("[{i}]"),
        (name, _) => format!("\"{name}\""),
    };
    match c.verb {
        Verb::Type => format!("typed \"{value}\" into {on}{}", if c.enter { " and pressed Enter" } else { "" }),
        Verb::Select => format!("chose \"{value}\" in {on}"),
        Verb::Click => format!("clicked {on}"),
        Verb::Press => format!("pressed {value}"),
        Verb::Open => format!("opened {value}"),
        Verb::Find => format!("searched the page for \"{value}\""),
        Verb::Read => format!("read about \"{value}\""),
        Verb::Scroll => format!("scrolled {}", if value.is_empty() { "down" } else { value }),
        verb => {
            let behind = if value.is_empty() { String::new() } else { format!(" {value}") };
            js::trim(&format!("{} {on}{behind}", verb.as_str())).to_string()
        }
    }
}
