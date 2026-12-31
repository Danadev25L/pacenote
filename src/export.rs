//! Turns a learned route into a plain Playwright script, so that a way found by an AI can become a normal test.

use std::sync::LazyLock;

use regex::Regex;

use crate::js;
use crate::trail::{Print, Route, Step};
use crate::types::{Kind, Verb};

const ROLE: [&str; 18] = [
    "button",
    "link",
    "textbox",
    "searchbox",
    "spinbutton",
    "combobox",
    "listbox",
    "checkbox",
    "radio",
    "switch",
    "tab",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "option",
    "slider",
    "treeitem",
    "gridcell",
];

/// Small functions that the script brings along: the name, the source, and which others it needs
const HELP: [(&str, &str, &[&str]); 10] = [
    ("iso", r"const iso = (text) => new Date(`${text} UTC`).toISOString().slice(0, 10);", &[]),
    ("us", r"const us = (text) => iso(text).replace(/(\d+)-(\d+)-(\d+)/, '$2/$3/$1');", &["iso"]),
    ("uk", r"const uk = (text) => iso(text).replace(/(\d+)-(\d+)-(\d+)/, '$3/$2/$1');", &["iso"]),
    ("eu", r"const eu = (text) => iso(text).replace(/(\d+)-(\d+)-(\d+)/, '$3.$2.$1');", &["iso"]),
    ("short", r"const short = (text) => us(text).replace(/\b0/g, '');", &["iso", "us"]),
    ("dash", r"const dash = (text) => text.replace(/\s+/g, '-');", &[]),
    ("low", r"const low = (text) => text.toLowerCase().replace(/\s+/g, '-');", &[]),
    ("under", r"const under = (text) => text.replace(/\s+/g, '_');", &[]),
    ("plus", r"const plus = (text) => encodeURIComponent(text).replace(/%20/g, '+');", &[]),
    ("url", "const url = encodeURIComponent;", &[]),
];

static SLOT: LazyLock<fancy_regex::Regex> = LazyLock::new(|| js::fancy(r"(?<!\{)\{(\w+?)(?::(\w+))?\}(?!\})", ""));

macro_rules! pattern {
    ($name:ident, $text:expr, $flags:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| js::re($text, $flags));
    };
}

/// A text as JavaScript writes it
fn quoted(s: &str) -> String {
    serde_json::Value::from(s).to_string()
}

/// The helpers that the script needs so far, in the order in which they are needed
#[derive(Default)]
struct Script {
    help: Vec<&'static str>,
}

impl Script {
    fn slot(&mut self, name: &str, form: &str) -> String {
        if form.is_empty() {
            return format!("input.{name}");
        }
        if let Some((form, _, needs)) = HELP.iter().find(|h| h.0 == form) {
            for h in needs.iter().chain([form]) {
                if !self.help.contains(h) {
                    self.help.push(h);
                }
            }
        }
        format!("{form}(input.{name})")
    }

    /// A text with slots as JavaScript: 'plain', input.city or `${input.guests} guests`. `force`: the form that every slot gets
    fn text(&mut self, s: &str, force: &str) -> String {
        pattern!(SECRET, r"^\{\{(\w+)\}\}$", "");
        let mut parts = Vec::new();
        let mut end = 0;
        for c in SLOT.captures_iter(s).flatten() {
            let (Some(all), Some(name)) = (c.get(0), c.get(1)) else { continue };
            let form = if force.is_empty() { c.get(2).map_or("", |m| m.as_str()) } else { force };
            parts.push((&s[end..all.start()], self.slot(name.as_str(), form)));
            end = all.end();
        }
        let rest = &s[end..];
        match &parts[..] {
            [] => SECRET.captures(s).map_or_else(|| quoted(s), |c| format!("process.env.{}", c[1].to_uppercase())),
            [("", slot)] if rest.is_empty() => slot.clone(),
            _ => {
                let plain = |t: &str| t.replace('\\', "\\\\").replace('`', "\\`").replace("${", "\\${");
                let slots: String = parts.iter().map(|(before, slot)| format!("{}${{{slot}}}", plain(before))).collect();
                format!("`{slots}{}`", plain(rest))
            }
        }
    }

    /// How Playwright finds a control again
    fn find(&mut self, p: &Print) -> String {
        pattern!(ROW, r"\{(\w+)\}", "");
        pattern!(ITEM, r"^(li|tr|article)\b", "");
        pattern!(CHILD, " >>? ", "");
        pattern!(LABEL, "^(password|date|time|datetime|month|week|color|file)$", "");
        let (at, way) = inside(&p.css);
        let row = ROW.captures(&p.row).map(|c| c[1].to_string());
        // The right button among many: the one in the row that names what is meant.
        let from = match &row {
            Some(slot) => {
                format!("{at}.locator('li, tr, article, [role=listitem], [role=row]').filter({{ hasText: input.{slot} }}).last()")
            }
            None => at,
        };
        let name = if p.name.is_empty() { &p.text } else { &p.name };
        if name.is_empty() && row.is_none() {
            return format!("{from}.locator({})", quoted(&way));
        }
        if name.is_empty() {
            let steps: Vec<_> = CHILD.split(&way).collect();
            let after = steps.iter().rposition(|x| ITEM.is_match(x)).map_or(steps.len() - 1, |k| k + 1);
            return format!("{from}.locator({}).first()", quoted(&steps[after..].join(" > ")));
        }
        let exact = if name.contains('{') { "" } else { ", exact: true" };
        let name = self.text(name, "");
        match p.role.as_str() {
            _ if p.kind == Kind::Text => format!("{from}.getByText({name}).first()"),
            role if ROLE.contains(&role) => format!("{from}.getByRole('{role}', {{ name: {name}{exact} }}).first()"),
            role if LABEL.is_match(role) => format!("{from}.getByLabel({name}).first()"),
            _ => format!("{from}.getByText({name}, {{ exact: true }}).first()"),
        }
    }

    fn line(&mut self, s: &Step) -> String {
        let print = s.print.clone().unwrap_or_default();
        let role = print.role.as_str();
        let at = s.print.as_ref().map(|p| self.find(p)).unwrap_or_default();
        let value = s.value.as_deref().unwrap_or_default();
        match s.verb {
            Verb::Open => format!("await page.goto({});", self.text(value, "")),
            Verb::Back => "await page.goBack();".to_string(),
            Verb::Press => format!("await page.keyboard.press({});", self.text(value, "")),
            Verb::Type if role != "file" => {
                let dated = matches!(role, "date" | "datetime" | "month") && value.contains('{');
                let enter = if s.enter { format!("\n  await {at}.press('Enter');") } else { String::new() };
                format!("await {at}.fill({});{enter}", self.text(value, if dated { "iso" } else { "" }))
            }
            Verb::Type | Verb::Upload => format!("await {at}.setInputFiles({});", self.text(value, "")),
            Verb::Select if role == "combobox" || role == "listbox" => {
                format!("await {at}.selectOption({{ label: {} }});", self.text(value, ""))
            }
            Verb::Select => format!("await {at}.click();"),
            Verb::Drag => format!("await {at}.dragTo({});", self.find(&s.to.clone().unwrap_or_default())),
            Verb::Hover => format!("await {at}.hover();"),
            Verb::Doubleclick => format!("await {at}.dblclick();"),
            Verb::Click if !s.state.is_empty() && matches!(role, "checkbox" | "radio" | "switch") => {
                format!("await {at}.{}();", if s.state == "on" { "check" } else { "uncheck" })
            }
            Verb::Click => format!("await {at}.click({});", if s.maybe { "{ timeout: 3000 }).catch(() => {}" } else { "" }),
            other => format!("// {} {value}", other.as_str()),
        }
    }

    fn step(&mut self, s: &Step) -> String {
        let name = s.print.as_ref().map(|p| p.name.as_str()).filter(|n| !n.is_empty());
        let chosen = quoted(name.or(s.value.as_deref()).unwrap_or_default());
        let note = if s.choose || !s.part.is_empty() { format!("  // This was a choice for that day: {chosen}\n") } else { String::new() };
        format!("{note}  {}", self.line(s))
    }
}

/// Playwright looks into web components by itself, but it has to be told about every frame.
/// Returns the frame and the way inside of it.
fn inside(css: &str) -> (String, String) {
    pattern!(FRAME, "(^|> )iframe[^>]*$", "");
    let mut at = "page".to_string();
    let mut rest = Vec::new();
    let all: Vec<_> = css.split(" >>> ").collect();
    for (i, part) in all.iter().enumerate() {
        rest.push(*part);
        if i + 1 < all.len() && FRAME.is_match(part) {
            at += &format!(".frameLocator({})", quoted(&rest.join(" >> ")));
            rest.clear();
        }
    }
    (at, rest.join(" >> "))
}

/// A name for the function, made of the first words of the task
fn name_of(goal: &str) -> String {
    pattern!(NAMES, r"\{\w+\}", "");
    pattern!(WORDS, "[a-z]+", "i");
    let goal = NAMES.replace_all(goal, " ");
    let words: Vec<_> = WORDS.find_iter(&goal).take(4).map(|m| m.as_str().to_lowercase()).collect();
    match &words[..] {
        [] => "task".to_string(),
        [first, more @ ..] => {
            let more: String = more.iter().map(|w| w[..1].to_uppercase() + &w[1..]).collect();
            format!("{first}{more}")
        }
    }
}

/// The source of a function that takes a Playwright page.
/// `route` is one from the memory (trail.rs), `origin` is the website, such as `https://shop.example`.
pub fn as_playwright(route: &Route, origin: &str) -> String {
    pattern!(SPACES, r"\s+", "");
    let mut script = Script::default();
    let mut lines: Vec<_> = route.steps.iter().map(|s| script.step(s)).collect();
    let end = &route.end.path;
    if !route.steps.is_empty() && !end.contains('#') {
        let path = if end.contains('{') { format!("new URL({}, at).pathname", script.text(end, "")) } else { quoted(end) };
        lines.push(format!("  await page.waitForURL((at) => at.pathname === {path});"));
    }
    lines.insert(0, format!("  await page.goto({});", script.text(&format!("{origin}{}", route.start), "")));
    let inputs: Vec<_> = route.inputs.iter().map(|(k, v)| format!("{k}: {}", quoted(v))).collect();
    let inputs = if inputs.is_empty() { String::new() } else { format!(", input = {{ {} }}", inputs.join(", ")) };
    let help = |name: &&str| HELP.iter().find(|h| h.0 == *name).map(|h| format!("{}\n", h.1));
    let help: String = script.help.iter().filter_map(help).collect();
    format!(
        "// {}\n// Learned by Pacenote on {}. Works with any Playwright page.\n{help}\nexport async function {}(page{inputs}) {{\n{}\n}}\n",
        SPACES.replace_all(&route.goal, " "),
        route.learned,
        name_of(&route.goal),
        lines.join("\n")
    )
}
