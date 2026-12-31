//! The replay: one HTML file that shows what the AI saw, what it answered and what happened.
//!
//! A run is drawn as a rally stage. The road is straight where the way was known by heart,
//! bends where the AI had to think, and makes a hairpin where something did not work.
//!
//! Everything in a trace comes from strangers' websites, so nothing of it is ever put into
//! the page as HTML, and the page is not allowed to load anything.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::engine::Engine;
use crate::guard::Asked;
use crate::js;
use crate::types::Spent;

/// Everything that happened in one run. An empty text or a zero means that there is nothing to tell.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Trace {
    pub goal: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub start: String,
    /// the time it began, such as `2026-12-31T01:02:03.456Z`
    pub began: String,
    pub browser: Engine,
    pub steps: Vec<Entry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Ended>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spent: Option<Spent>,
    /// how long it took, in milliseconds
    pub ms: u64,
    /// texts on pages that tried to give orders
    pub flagged: Vec<String>,
    pub asked: Vec<Asked>,
    /// a shorter name for the list of several runs
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label: String,
}

/// How a run ended
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ended {
    pub ok: bool,
    pub answer: String,
    /// what was missing, or empty if somebody looked and found nothing
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// One round: what the AI saw, what it said and what was done
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub n: usize,
    pub url: String,
    pub title: String,
    /// milliseconds since the beginning
    pub at: u64,
    pub did: Vec<Did>,
    /// `known`: walked by heart, `check`: a second look at the result, empty: a normal round
    #[serde(skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// the notes the AI got
    #[serde(skip_serializing_if = "String::is_empty")]
    pub view: String,
    /// were they the whole page?
    #[serde(skip_serializing_if = "no")]
    pub whole: bool,
    /// how many controls the notes show ...
    #[serde(skip_serializing_if = "zero")]
    pub shown: u64,
    /// ... of how many
    #[serde(skip_serializing_if = "zero")]
    pub of: u64,
    /// what the notes left out
    #[serde(skip_serializing_if = "String::is_empty")]
    pub left: String,
    /// what the AI was told besides the notes
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub said: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub model: String,
    #[serde(rename = "in", skip_serializing_if = "zero")]
    pub input: u64,
    #[serde(rename = "out", skip_serializing_if = "zero")]
    pub output: u64,
    #[serde(skip_serializing_if = "free")]
    pub cost: f64,
    /// how long the AI took
    #[serde(skip_serializing_if = "zero")]
    pub ms: u64,
}

/// One command and what came of it
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Did {
    pub say: String,
    pub ok: bool,
    /// it arrived, but nothing has changed
    pub idle: bool,
    /// the number of the control
    #[serde(skip_serializing_if = "Option::is_none")]
    pub i: Option<u32>,
}

fn no(b: &bool) -> bool {
    !*b
}
fn zero(n: &u64) -> bool {
    *n == 0
}
fn free(n: &f64) -> bool {
    *n == 0.0
}

const STYLE: &str = include_str!("../js/replay.css");
/// It runs in the report, not here.
const APP: &str = include_str!("../js/replay.js");

/// Text from a stranger, made harmless for a place where HTML is read
fn safe(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Draws one run or several of them. Without a `title` it is the task, or how many runs there are.
/// Returns a complete HTML page.
pub fn report(runs: &[Trace], title: &str) -> String {
    let title = match runs {
        _ if !title.is_empty() => title.to_string(),
        [one] => one.goal.clone(),
        many => format!("{} runs", many.len()),
    };
    let runs: Vec<_> = runs.iter().map(|r| Trace { spent: Some(r.spent.unwrap_or_default()), ..r.clone() }).collect();
    let data = serde_json::to_string(&runs).unwrap_or_else(|_| "[]".to_string());
    let data = data.replace('<', "\\u003c").replace(['\u{2028}', '\u{2029}'], " ");
    let title = safe(&title);
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<title>{title} – Pacenote</title>
<style>
{STYLE}</style>
</head>
<body>
<header>
<div id="all"></div>
<h1 id="task"></h1>
<p class="big" id="answer"></p>
<p class="facts" id="facts"></p>
<div id="guard"></div>
</header>
<main id="main">
<div id="stage"><svg id="road" aria-hidden="true"></svg><ol id="steps" aria-label="Steps"></ol></div>
<section id="pad" aria-live="polite" aria-label="Details of the chosen step" tabindex="0"></section>
</main>
<script type="application/json" id="runs">{data}</script>
<script>({app})()</script>
</body>
</html>
"#,
        title = js::slice(&title, 0, 120),
        app = APP.trim_end(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_empty_is_only_written_where_somebody_looked() {
        let steps = vec![Entry { extra: Some(String::new()), ..Entry::default() }, Entry::default()];
        let result = Some(Ended { ok: true, why: Some(String::new()), ..Ended::default() });
        let mut run = Trace { label: "tea, before".into(), steps, result, ..Trace::default() };
        let json = |t: &Trace| serde_json::to_string(t).expect("a trace is JSON");
        assert!(json(&run).ends_with(r#","asked":[],"label":"tea, before"}"#));
        assert_eq!((json(&run).matches(r#""extra":"""#).count(), json(&run).matches(r#""why":"""#).count()), (1, 1));
        run.result = Some(Ended { ok: true, ..Ended::default() });
        assert!(json(&run).contains(r#""result":{"ok":true,"answer":""}"#));
    }

    #[test]
    fn strangers_cannot_put_html_into_the_report() {
        let steps = vec![Entry { title: "</script><b>".into(), said: "a\u{2028}b".into(), ..Default::default() }];
        let run = Trace { goal: "Buy <tea> & \"cake\"".into(), steps, ..Default::default() };
        let html = report(std::slice::from_ref(&run), "");
        assert!(html.contains("<title>Buy &lt;tea&gt; &amp; &quot;cake&quot; – Pacenote</title>"));
        assert!(html.contains(r"\u003c/script>\u003cb>") && html.contains("a b") && !html.contains("</script><b>"));
        assert!(html.contains(r#""spent":{"calls":0"#) && html.contains("(function app() {"));
        assert!(report(&[run.clone(), run.clone()], "").contains("<title>2 runs – Pacenote</title>"));
        assert!(report(&[run], &"x".repeat(200)).contains(&format!("<title>{} – Pacenote</title>", "x".repeat(120))));
    }
}
