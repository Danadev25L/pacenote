//! How the AIs are asked. The companies are played by `fake.rs`.
//!
//! All of these tests need settings from outside (addresses, keys, PATH), and those belong to the whole
//! program. So they are set in one place, and everything runs in one test, one part after the other.

mod fake;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fake::{FakeAi, Say};
use pacenote::ai::{Ai, AiOptions, Question, Via, has_ai, make_ai, usable};
use serde_json::json;
use tokio_util::sync::CancellationToken;

type Next = Arc<Mutex<VecDeque<Say>>>;

fn set(name: &str, value: &str) {
    // SAFETY: this file has only one test, and nobody else reads the settings while they change.
    unsafe { std::env::set_var(name, value) }
}

fn q(system: &str, text: &str) -> Question {
    Question { system: system.into(), text: text.into(), ..Question::default() }
}

struct Try {
    server: FakeAi,
    next: Next,
}

impl Try {
    fn answers<const N: usize>(&self, list: [Say; N]) {
        *self.next.lock().unwrap() = list.into();
    }
}

#[tokio::test]
async fn all_ways_to_ask_an_ai() {
    let next: Next = Arc::default();
    let list = next.clone();
    let server = FakeAi::new(move |_| list.lock().unwrap().pop_front().unwrap_or_else(|| "ok".into())).await;
    set("ANTHROPIC_BASE_URL", &server.url);
    set("ANTHROPIC_API_KEY", "test-key");
    set("PACENOTE_BASE_URL", &format!("{}/v1", server.url));
    set("PACENOTE_API_KEY", "other-key");
    set("OLLAMA_HOST", &server.url);
    set("OPENAI_API_KEY", "");
    let t = Try { server, next };
    text_tokens_cost_and_settings(&t).await;
    json_by_a_schema_and_a_second_model(&t).await;
    asks_again_only_if_that_helps(&t).await;
    the_openai_style_of_server(&t).await;
    knows_which_ais_can_be_asked();
    a_busy_server_is_asked_again(&t).await;
    does_not_wait_forever(&t).await;
    stops_when_it_is_told_to(&t).await;
    through_the_command_of_claude_code().await;
}

async fn text_tokens_cost_and_settings(t: &Try) {
    t.answers(["click 12\nnext: price".into()]);
    let claude = make_ai("claude-haiku-5-5", AiOptions::default());
    let a = claude.ask(Question { images: vec![b"png".to_vec()], ..q("rules", "page") }).await.unwrap();
    assert_eq!(a.text, "click 12\nnext: price");
    assert_eq!((a.input, a.cached, a.output), (150, 50, 9));
    assert!((a.cost - (100.0 * 0.1 + 50.0 * 0.01 + 9.0 * 0.5) / 1e6).abs() < 1e-12);
    assert_eq!(claude.total().calls, 1);
    let sent = t.server.last();
    let key = sent.headers.get("authorization").or(sent.headers.get("x-api-key")).unwrap();
    assert!(key.contains("test-key"));
    assert_eq!((sent.images, sent.text.as_str(), sent.system.as_str()), (1, "page", "rules"));
    assert_eq!(sent.body["output_config"], json!({ "effort": "low" }));
    assert_eq!(sent.body["system"][0]["cache_control"]["type"], "ephemeral");
    assert_eq!(sent.body.get("fallbacks"), None, "Haiku has no other model to fall back to");
    for k in ["temperature", "top_p", "thinking", "tool_choice"] {
        assert_eq!(sent.body.get(k), None);
    }
    claude.ask(Question { effort: Some(String::new()), ..q("s", "t") }).await.unwrap();
    assert_eq!(t.server.last().body["output_config"], json!({ "effort": "low" }), "nothing said is not the same as a setting of its own");
    let harder = make_ai("claude-haiku-5-5", AiOptions { effort: Some("medium".into()), ..AiOptions::default() });
    harder.ask(q("s", "t")).await.unwrap();
    assert_eq!(t.server.last().body["output_config"], json!({ "effort": "medium" }));
}

async fn json_by_a_schema_and_a_second_model(t: &Try) {
    t.answers([r#"{"done":true,"missing":""}"#.into()]);
    let schema = json!({ "type": "object", "properties": { "done": { "type": "boolean" }, "missing": { "type": "string" } }, "required": ["done", "missing"], "additionalProperties": false });
    let ask = Question { schema: Some(schema.clone()), effort: Some("medium".into()), ..q("s", "t") };
    let a = make_ai("claude-opus-5-6", AiOptions::default()).ask(ask).await.unwrap();
    assert_eq!(a.json, Some(json!({ "done": true, "missing": "" })));
    let sent = t.server.last();
    assert_eq!(sent.body["fallbacks"], "default");
    assert!(sent.headers["anthropic-beta"].contains("server-side-fallback"));
    assert_eq!(sent.body["output_config"], json!({ "effort": "medium", "format": { "type": "json_schema", "schema": schema } }));
}

/// An answer that does not fit the schema is asked for again, a refusal is not.
async fn asks_again_only_if_that_helps(t: &Try) {
    let haiku = make_ai("claude-haiku-5-5", AiOptions::default());
    t.answers([Say::Stop("schema_enforcement_failed", "{\"do"), r#"{"a":1}"#.into()]);
    let before = t.server.seen().len();
    let a = haiku.ask(Question { schema: Some(json!({ "type": "object" })), ..q("s", "t") }).await.unwrap();
    assert_eq!(a.json, Some(json!({ "a": 1 })));
    assert_eq!(t.server.seen().len() - before, 2);
    t.answers([Say::Stop("refusal", "")]);
    let e = haiku.ask(q("s", "t")).await.unwrap_err();
    assert!(e.last && e.text.contains("declined"), "{e}");
    t.answers([Say::Error(401, "authentication_error", "invalid x-api-key".into())]);
    let e = haiku.ask(q("s", "t")).await.unwrap_err();
    assert!(e.last && e.text.contains("ant auth login"), "{e}");
}

/// Nothing is added to a question that makes it cost more.
#[cfg(unix)]
async fn through_the_command_of_claude_code() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("pacenote-ai-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // It tells what it was asked, and with which settings.
    let script = r#"#!/bin/sh
while [ $# -gt 0 ]; do
  case "$1" in --model) model=$2;; --effort) effort=$2;; --system-prompt) system=$2;; esac
  shift
done
read -r text
echo "{\"result\":\"$model|$effort|$system|$text|$DISABLE_PROMPT_CACHING|$CLAUDE_CODE_DISABLE_TERMINAL_TITLE\",\"usage\":{\"input_tokens\":90,\"cache_read_input_tokens\":10,\"output_tokens\":5},\"total_cost_usd\":0.25}"
"#;
    let file = dir.join("claude");
    std::fs::write(&file, script).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    let was = ["PATH", "PACENOTE_HOME"].map(|k| (k, std::env::var(k).ok()));
    set("PATH", &dir.to_string_lossy());
    set("PACENOTE_HOME", &dir.to_string_lossy());
    let cli = make_ai("claude-haiku-5-5", AiOptions { via: Some(Via::Cli), ..AiOptions::default() });
    let a = cli.ask(q("rules", "page")).await;
    for (k, v) in was {
        // SAFETY: see `set`
        v.map_or_else(|| unsafe { std::env::remove_var(k) }, |v| set(k, &v));
    }
    std::fs::remove_dir_all::<&PathBuf>(&dir).unwrap();
    let a = a.unwrap();
    assert_eq!((a.text.as_str(), a.input, a.cached, a.output, a.cost), ("claude-haiku-5-5|low|rules|page|1|1", 100, 10, 5, 0.25));
}

#[cfg(not(unix))]
async fn through_the_command_of_claude_code() {}

/// Any server, Ollama, and a missing key
async fn the_openai_style_of_server(t: &Try) {
    t.answers(["<think>hm, let me see</think>\nclick 3".into()]);
    let mine = make_ai("custom:my-model", AiOptions::default());
    let a = mine.ask(Question { images: vec![b"x".to_vec()], ..q("rules", "page") }).await.unwrap();
    assert_eq!(a.text, "click 3");
    assert_eq!((a.input, a.cached, a.output, a.cost), (120, 20, 7, 0.0));
    let sent = t.server.last();
    assert_eq!((sent.headers["authorization"].as_str(), sent.images, sent.model.as_str()), ("Bearer other-key", 1, "my-model"));
    t.answers(["Sure! ```json\n{\"route\": 2}\n```".into()]);
    let schema = Some(json!({ "type": "object" }));
    let a = make_ai("ollama:qwen", AiOptions::default()).ask(Question { schema: schema.clone(), ..q("s", "t") }).await.unwrap();
    assert_eq!(a.json, Some(json!({ "route": 2 })));
    assert_eq!(t.server.last().headers.get("authorization"), None);
    assert_eq!(t.server.last().schema, schema);
    let e = make_ai("openai:gpt", AiOptions::default()).ask(q("s", "t")).await.unwrap_err();
    assert!(e.last && e.text.contains("OPENAI_API_KEY"), "{e}");
}

fn knows_which_ais_can_be_asked() {
    assert_eq!(["claude-opus-5-6", "custom:m", "ollama:qwen", "openai:gpt"].map(usable), [true, true, true, false]);
    set("OPENAI_API_KEY", "x");
    assert!(usable("openai:gpt") && has_ai());
    set("OPENAI_API_KEY", "");
}

/// A wrong question is not asked again.
async fn a_busy_server_is_asked_again(t: &Try) {
    let mine = make_ai("custom:m", AiOptions::default());
    t.answers([Say::Error(503, "", "busy".into()), "fine".into()]);
    assert_eq!(mine.ask(q("s", "t")).await.unwrap().text, "fine");
    t.answers([Say::Error(404, "", "no such model".into()), "never".into()]);
    let e = mine.ask(q("s", "t")).await.unwrap_err();
    assert!(e.last && e.text.contains("no such model"), "{e}");
    t.answers([]);
}

async fn does_not_wait_forever(t: &Try) {
    t.answers([Say::Silence, Say::Silence, Say::Silence]);
    let t0 = Instant::now();
    let slow = make_ai("ollama:slow", AiOptions { patience: Some(150), ..AiOptions::default() });
    let e = slow.ask(q("s", "t")).await.unwrap_err();
    assert_eq!(e.text, "ollama:slow did not answer within 0 seconds");
    assert!(t0.elapsed() < Duration::from_secs(4));
    t.answers([]);
}

async fn stops_when_it_is_told_to(t: &Try) {
    let mine = make_ai("custom:m", AiOptions::default());
    let stop = CancellationToken::new();
    stop.cancel();
    assert_eq!(mine.ask(Question { signal: Some(stop), ..q("s", "t") }).await.unwrap_err().text, "stopped");
    // Also in the middle of waiting for an answer
    t.answers([Say::Silence]);
    let stop = CancellationToken::new();
    let later = stop.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        later.cancel();
    });
    let t0 = Instant::now();
    let e = mine.ask(Question { signal: Some(stop), ..q("s", "t") }).await.unwrap_err();
    assert!(!e.last && e.text == "stopped" && t0.elapsed() < Duration::from_secs(1), "{e}");
}
