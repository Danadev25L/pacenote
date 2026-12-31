//! Talking to an AI. One small function, `ask`, for every provider:
//!
//! ```text
//! claude-opus-5-6            Claude through the official library, or through the `claude`
//!                            command if you use Claude Code and have no API key
//! openai:<model>             OpenAI          (OPENAI_API_KEY)
//! gemini:<model>             Google          (GEMINI_API_KEY)
//! openrouter:<model>         OpenRouter      (OPENROUTER_API_KEY)
//! ollama:<model>             a model on your own computer, free
//! custom:<model>             any OpenAI-style server (PACENOTE_BASE_URL, PACENOTE_API_KEY)
//! ```

use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use anthropic::error::{ConfigError, RequestError};
use anthropic::transport::ReqwestClient;
use anthropic::types::beta::messages as beta;
use anthropic::types::messages as normal;
use anthropic::{ApiErrorKind, CallError, Client, ClientBuilder, StreamError};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures_util::future::BoxFuture;
use regex::Regex;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

use crate::trail::home;
use crate::types::{Error, Result, Spent};
use crate::{js, net};

/// Long enough for a model on your own computer that has to be loaded first.
const PATIENCE: u64 = 180_000;
const HELP: &str = "No AI is set up. Sign in with `ant auth login`, or set ANTHROPIC_API_KEY, or install Claude Code, or pass --model ollama:<name> for a local model.";

/// Models that may decline a request; the API then lets another model answer.
static FALLBACK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^claude-(opus-5|fable-5|sonnet-5-[56])").expect("a fixed pattern"));
static SIGN_IN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)api ?key|auth").expect("a fixed pattern"));
/// What the `claude` command says when asking it again would not help
static HOPELESS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)log ?in|auth|credit|usage limit|can't help with|usage policy").expect("a fixed pattern"));
static THOUGHTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^<think>(?s:.*?)</think>\s*").expect("a fixed pattern"));
static WRAPPING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)\A.*?```(?:json)?\s*\n|\n```.*\z").expect("a fixed pattern"));

/// What an AI is asked. `system` are the instructions, `text` is the question.
#[derive(Clone, Debug, Default)]
pub struct Question {
    pub system: String,
    pub text: String,
    /// pictures in the PNG format
    pub images: Vec<Vec<u8>>,
    /// a JSON schema, if the answer has to be data
    pub schema: Option<Value>,
    /// how hard it should think: low, medium or high
    pub effort: Option<String>,
    /// how long the answer may get, in tokens
    pub max: Option<u32>,
    pub signal: Option<CancellationToken>,
}

/// What it said, and what that has cost.
#[derive(Clone, Debug, Default)]
pub struct Answer {
    pub text: String,
    /// the answer as data, if there was a schema
    pub json: Option<Value>,
    pub input: u64,
    pub output: u64,
    pub cached: u64,
    /// US dollars
    pub cost: f64,
    pub ms: u64,
    pub model: String,
}

/// Anything that can be asked. Tests and other programs bring their own.
pub trait Ai: Send + Sync {
    fn model(&self) -> &str;
    fn ask(&self, q: Question) -> BoxFuture<'_, Result<Answer>>;
}

/// The two ways to Claude: with a key, or through the command of Claude Code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    Sdk,
    Cli,
}

/// Settings of `make_ai`.
#[derive(Clone, Debug, Default)]
pub struct AiOptions {
    pub effort: Option<String>,
    pub via: Option<Via>,
    /// how long one answer may take, in milliseconds
    pub patience: Option<u64>,
}

/// Where a model is reached.
enum Way {
    Claude(Mutex<Option<Client>>),
    /// the `claude` command, if it is there
    Command(Option<PathBuf>),
    Server(Server),
}

/// An AI of one of the companies, or one on your own computer.
pub struct Model {
    model: String,
    way: Way,
    effort: Option<String>,
    patience: Duration,
    total: Mutex<Spent>,
}

/// An answer as it comes from one of the ways.
struct Raw {
    text: String,
    input: u64,
    output: u64,
    cached: u64,
    wrote: u64,
    cost: Option<f64>,
}

impl Model {
    /// Everything it was asked so far, added up.
    pub fn total(&self) -> Spent {
        *self.total.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn count(&self, a: &Answer) {
        let mut total = self.total.lock().unwrap_or_else(PoisonError::into_inner);
        total.calls += 1;
        total.input += a.input;
        total.output += a.output;
        total.cost += a.cost;
    }

    /// Asks once, and up to three times more if that may help.
    async fn tries(&self, q: Question) -> Result<Answer> {
        let stop = q.signal.clone().unwrap_or_default();
        let mut late = 0;
        for i in 0.. {
            let t = Instant::now();
            let got = tokio::select! {
                biased;
                () = stop.cancelled() => Err(Error::new("stopped")),
                r = tokio::time::timeout(self.patience, self.once(&q)) => r.unwrap_or_else(|_| {
                    late += 1;
                    Err(Error::new(format!("{} did not answer within {} seconds", self.model, js::round(self.patience.as_secs_f64()))))
                }),
            };
            match got {
                Ok(mut a) => {
                    a.ms = js::round(t.elapsed().as_secs_f64() * 1000.0) as u64;
                    self.count(&a);
                    return Ok(a);
                }
                Err(e) if e.last || late > 1 || i == 3 || stop.is_cancelled() => return Err(e),
                Err(_) => {}
            }
            let pause = Duration::from_secs_f64((800.0 * f64::from(1u32 << i) + random() * 400.0) / 1000.0);
            tokio::select! { () = stop.cancelled() => {}, () = tokio::time::sleep(pause) => {} }
        }
        unreachable!("the fourth try returns")
    }

    async fn once(&self, q: &Question) -> Result<Answer> {
        let effort = [&q.effort, &self.effort].into_iter().flatten().find(|e| !e.is_empty()).map_or("low", |e| e);
        let raw = match &self.way {
            Way::Claude(held) => claude(&client(held)?, &self.model, q, effort).await?,
            Way::Command(bin) => command(bin.as_ref(), &self.model, q, effort).await?,
            Way::Server(server) => server.ask(q).await?,
        };
        let name = if let Way::Server(s) = &self.way { &s.name } else { &self.model };
        let cost = raw.cost.unwrap_or_else(|| price(name, raw.input, raw.output, raw.cached, raw.wrote));
        let json = if q.schema.is_some() { Some(read_json(&raw.text)?) } else { None };
        Ok(Answer {
            text: raw.text,
            json,
            input: raw.input,
            output: raw.output,
            cached: raw.cached,
            cost,
            ms: 0,
            model: self.model.clone(),
        })
    }
}

impl Ai for Model {
    fn model(&self) -> &str {
        &self.model
    }
    fn ask(&self, q: Question) -> BoxFuture<'_, Result<Answer>> {
        Box::pin(self.tries(q))
    }
}

/// A number from 0 to 1, so that many who wait do not all come back at the same moment.
fn random() -> f64 {
    RandomState::new().build_hasher().finish() as f64 / u64::MAX as f64
}

/// A setting from outside. An empty one counts as not set.
fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// The AI for hard moments.
pub fn strong() -> String {
    setting("PACENOTE_MODEL").unwrap_or_else(|| "claude-opus-5-6".into())
}

/// The AI for normal steps.
pub fn fast() -> String {
    setting("PACENOTE_FAST_MODEL").unwrap_or_else(|| "claude-haiku-5-5".into())
}

fn which(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(name)).find(|p| p.exists())
}

/// Did somebody sign in with the `ant` command, or give a key?
fn signed_in() -> bool {
    if ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_PROFILE"].into_iter().any(|k| setting(k).is_some()) {
        return true;
    }
    let config = setting("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| Some(std::env::home_dir()?.join(".config")));
    config.and_then(|c| std::fs::read_dir(c.join("anthropic")).ok()).is_some_and(|mut files| files.next().is_some())
}

/// `ollama:qwen` is the model `qwen` of `ollama`.
fn parts(model: &str) -> Option<(&str, &str)> {
    let (provider, name) = model.split_once(':')?;
    (["openai", "gemini", "openrouter", "ollama", "custom"].contains(&provider) && !name.is_empty()).then_some((provider, name))
}

/// Can this AI be asked without any further setup?
pub fn usable(model: &str) -> bool {
    let Some((provider, name)) = parts(model) else { return signed_in() || which("claude").is_some() };
    let s = Server::new(provider, name);
    !s.base.is_empty() && (provider == "custom" || s.key.is_empty() || setting(s.key).is_some())
}

/// Can a task be done without any further setup?
pub fn has_ai() -> bool {
    usable(&fast())
}

/// The AI with this name: `claude-haiku-5-5`, `ollama:qwen` and so on.
pub fn make_ai(model: &str, o: AiOptions) -> Arc<Model> {
    let way = match parts(model) {
        Some((provider, name)) => Way::Server(Server::new(provider, name)),
        None => match o.via {
            Some(Via::Sdk) => Way::Claude(Mutex::default()),
            Some(Via::Cli) => Way::Command(which("claude")),
            None if signed_in() => Way::Claude(Mutex::default()),
            None => which("claude").map_or_else(|| Way::Claude(Mutex::default()), |bin| Way::Command(Some(bin))),
        },
    };
    let patience = Duration::from_millis(o.patience.filter(|&p| p > 0).unwrap_or(PATIENCE));
    Arc::new(Model { model: model.into(), way, effort: o.effort, patience, total: Mutex::default() })
}

/// US dollars per million tokens: in, out, read again from cache. Used to show what a run cost.
fn prices(model: &str) -> Option<[f64; 3]> {
    Some(match model {
        "claude-haiku-5-5" => [0.1, 0.5, 0.01],
        "claude-sonnet-5-6" => [2.0, 10.0, 0.1],
        "claude-opus-5-6" | "claude-opus-5-5" => [4.0, 20.0, 0.2],
        "claude-fable-5-2" => [8.0, 40.0, 0.2],
        _ => return None,
    })
}

/// What an answer costs in US dollars, by the price list. Putting tokens into the cache costs a quarter more.
/// `input` are all tokens that went in, `cached` and `wrote` are the parts of them that came from the cache or went into it.
pub fn price(model: &str, input: u64, output: u64, cached: u64, wrote: u64) -> f64 {
    let Some(p) = prices(model) else { return 0.0 };
    let (input, output, cached, wrote) = (input as f64, output as f64, cached as f64, wrote as f64);
    ((input - cached + wrote / 4.0) * p[0] + cached * p[2] + output * p[1]) / 1e6
}

/// The JSON in an answer, also if the AI wrapped it into words.
pub fn read_json(text: &str) -> Result<Value> {
    let bare = WRAPPING.replace_all(text, "");
    let (from, to) = (bare.find(['{', '[']), bare.rfind(['}', ']']));
    let (Some(from), Some(to)) = (from, to) else { return Err(Error::new("the AI did not answer with JSON")) };
    if to < from {
        return Err(Error::new("the AI did not answer with JSON"));
    }
    let mut data = serde_json::from_str(&js::mend(&bare[from..=to]))?;
    plain(&mut data);
    Ok(data)
}

/// JavaScript knows no difference between 1 and 1.0, and people expect to read `1`.
fn plain(v: &mut Value) {
    match v {
        Value::Array(list) => list.iter_mut().for_each(plain),
        Value::Object(map) => map.values_mut().for_each(plain),
        Value::Number(n) => {
            let whole = n.as_f64().filter(|x| n.is_f64() && x.fract() == 0.0 && x.abs() < 9e15);
            if let Some(x) = whole {
                *v = Value::from(x as i64);
            }
        }
        _ => {}
    }
}

// --------------------------------------------------------- Claude, official library

/// One client for all questions, made when the first one is asked.
fn client(held: &Mutex<Option<Client>>) -> Result<Client> {
    let mut held = held.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(c) = &*held {
        return Ok(c.clone());
    }
    let start = || ClientBuilder::from_env().max_retries(3);
    let made = start().build().or_else(|e| match e {
        // This computer has no certificates.
        ConfigError::Transport { .. } => start().http_client(ReqwestClient::configure(|b| b.tls_certs_merge(net::usual()))?).build(),
        e => Err(e),
    });
    let made = made.map_err(|e| match e {
        ConfigError::Credentials { .. } | ConfigError::MissingSetting { .. } => Error::last(HELP),
        e => refused(None, &e.to_string(), true),
    })?;
    Ok(held.insert(made).clone())
}

/// Puts an error of the library into words, and says whether asking again would help.
fn refused(kind: Option<ApiErrorKind>, text: &str, last: bool) -> Error {
    use ApiErrorKind::{Authentication, BadRequest, NotFound, PermissionDenied};
    if kind == Some(Authentication) || SIGN_IN.is_match(text) {
        return Error::last(HELP);
    }
    Error { text: text.into(), last: last || matches!(kind, Some(BadRequest | NotFound | PermissionDenied)) }
}

impl From<CallError> for Error {
    fn from(e: CallError) -> Self {
        match &e {
            CallError::Api(api) => refused(Some(api.kind()), &e.to_string(), false),
            CallError::Request(RequestError::MissingCredentials { .. }) => Error::last(HELP),
            _ => refused(None, &e.to_string(), false),
        }
    }
}

impl From<StreamError> for Error {
    fn from(e: StreamError) -> Self {
        refused(None, &e.to_string(), false)
    }
}

/// How an answer of Claude ended, and what it used.
struct Ending<'a> {
    stop: &'a str,
    why: Option<&'a str>,
    text: String,
    input: i64,
    output: i64,
    cached: Option<i64>,
    wrote: Option<i64>,
}

impl Ending<'_> {
    fn read(self, q: &Question) -> Result<Raw> {
        if self.stop == "refusal" {
            return Err(Error::last(format!("The AI declined: {}", self.why.filter(|w| !w.is_empty()).unwrap_or("no reason given"))));
        }
        if self.stop == "schema_enforcement_failed" || (q.schema.is_some() && self.stop == "max_tokens") {
            return Err(Error::new(format!("no usable answer ({})", self.stop)));
        }
        let count = |n: i64| u64::try_from(n).unwrap_or(0);
        let (cached, wrote) = (count(self.cached.unwrap_or(0)), count(self.wrote.unwrap_or(0)));
        Ok(Raw { text: self.text, input: count(self.input) + cached + wrote, output: count(self.output), cached, wrote, cost: None })
    }
}

async fn claude(client: &Client, model: &str, q: &Question, effort: &str) -> Result<Raw> {
    if FALLBACK.is_match(model) { with_fallback(client, model, q, effort).await } else { without_fallback(client, model, q, effort).await }
}

async fn without_fallback(client: &Client, model: &str, q: &Question, effort: &str) -> Result<Raw> {
    use normal::{
        CacheControl, ContentBlockParam, EffortLevel, ImageBlockParam, JsonOutputFormat, MessageParam, OutputConfig, TextBlockParam,
    };
    let picture = |b: &Vec<u8>| ImageBlockParam::from_bytes(b, normal::Base64ImageSourceMediaType::Png).into();
    let mut content: Vec<ContentBlockParam> = q.images.iter().map(picture).collect();
    content.push(ContentBlockParam::text(&q.text));
    let mut output = OutputConfig::new().effort(EffortLevel::from_raw(effort));
    if let Some(schema) = &q.schema {
        output = output.format(JsonOutputFormat::new(schema.clone()));
    }
    let params = normal::MessageCreateParams::new(model, [MessageParam::user(content)], i64::from(q.max.unwrap_or(4000)))
        // The instructions never change during a run, so they are paid for once.
        .system([TextBlockParam::new(&q.system).cache_control(CacheControl::ephemeral())])
        .output_config(output);
    let m = client.messages().create_stream(params).accumulate().await?.final_message().await?;
    let why = if let Some(normal::StopDetails::Refusal(r)) = &m.stop_details { r.explanation.as_deref() } else { None };
    Ending {
        stop: m.stop_reason.as_ref().map_or("", |s| s.as_str()),
        why,
        text: m.text(),
        input: m.usage.input_tokens,
        output: m.usage.output_tokens,
        cached: m.usage.cache_read_input_tokens,
        wrote: m.usage.cache_creation_input_tokens,
    }
    .read(q)
}

/// The same question, with the wish that another model answers if this one declines.
async fn with_fallback(client: &Client, model: &str, q: &Question, effort: &str) -> Result<Raw> {
    use beta::{BetaCacheControl, BetaContentBlockParam, BetaEffortLevel, BetaFallbacksParam, BetaImageBlockParam, BetaJsonOutputFormat};
    use beta::{BetaMessageParam, BetaOutputConfig, BetaTextBlockParam};
    let picture = |b: &Vec<u8>| BetaImageBlockParam::from_bytes(b, beta::BetaBase64ImageSourceMediaType::Png).into();
    let mut content: Vec<BetaContentBlockParam> = q.images.iter().map(picture).collect();
    content.push(BetaContentBlockParam::text(&q.text));
    let mut output = BetaOutputConfig::new().effort(BetaEffortLevel::from_raw(effort));
    if let Some(schema) = &q.schema {
        output = output.format(BetaJsonOutputFormat::new(schema.clone()));
    }
    let params = beta::MessageCreateParams::new(model, [BetaMessageParam::user(content)], i64::from(q.max.unwrap_or(4000)))
        .add_beta("server-side-fallback-2026-07-01")
        .fallbacks(BetaFallbacksParam::Default)
        .system([BetaTextBlockParam::new(&q.system).cache_control(BetaCacheControl::ephemeral())])
        .output_config(output);
    let m = client.beta().messages().create_stream(params).accumulate().await?.final_message().await?;
    let why = if let Some(beta::BetaStopDetails::Refusal(r)) = &m.stop_details { r.explanation.as_deref() } else { None };
    Ending {
        stop: m.stop_reason.as_ref().map_or("", |s| s.as_str()),
        why,
        text: m.text(),
        input: m.usage.input_tokens,
        output: m.usage.output_tokens,
        cached: m.usage.cache_read_input_tokens,
        wrote: m.usage.cache_creation_input_tokens,
    }
    .read(q)
}

// --------------------------------------- Claude, through the command of Claude Code

/// Left alone, the command puts every question into a cache, which doubles its price although nobody asks it again,
/// and at times it asks a second question to find a title.
const PLAIN: [(&str, &str); 2] = [("DISABLE_PROMPT_CACHING", "1"), ("CLAUDE_CODE_DISABLE_TERMINAL_TITLE", "1")];

/// A folder with nothing in it: the command looks through the folder it is started in,
/// and no files or instructions from there should leak into the question.
fn nowhere() -> Result<PathBuf> {
    let empty = home().join("empty");
    let mut make = std::fs::DirBuilder::new();
    make.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
    make.create(&empty)?;
    Ok(empty)
}

async fn command(bin: Option<&PathBuf>, model: &str, q: &Question, effort: &str) -> Result<Raw> {
    let bin = bin.ok_or_else(|| Error::last(HELP))?;
    let pictures = !q.images.is_empty();
    let mut run = tokio::process::Command::new(bin);
    run.args(["-p", "--model", model, "--effort", effort, "--tools", "", "--strict-mcp-config", "--setting-sources", ""]);
    run.args(["--no-session-persistence", "--disable-slash-commands", "--system-prompt", &q.system, "--output-format"]);
    run.args(if pictures { &["stream-json", "--input-format", "stream-json", "--verbose"][..] } else { &["json"] });
    if let Some(schema) = &q.schema {
        run.args(["--json-schema", &schema.to_string()]);
    }
    run.envs(PLAIN.into_iter().filter(|(k, _)| std::env::var_os(k).is_none()));
    run.current_dir(nowhere()?).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    let mut child = run.spawn()?;
    let stdin = child.stdin.take();
    let text = if pictures {
        format!("{}\n", json!({ "type": "user", "message": { "role": "user", "content": shown(q) } }))
    } else {
        q.text.clone()
    };
    let tell = async move {
        // If it has ended already, its output says why.
        if let Some(mut stdin) = stdin {
            let _ = stdin.write_all(text.as_bytes()).await;
            let _ = stdin.shutdown().await;
        }
    };
    let ((), out) = tokio::join!(tell, child.wait_with_output());
    let out = out?;
    let (said, err) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    heard(&said, &err, pictures, out.status.code())
        .map_err(|e| if e.last { e } else { Error::new(format!("claude: {} {}", js::slice(&e.text, 0, 200), js::slice(&err, 0, 200))) })
}

/// The pictures and the text of a question, as Claude wants them.
fn shown(q: &Question) -> Vec<Value> {
    let picture =
        |b: &Vec<u8>| json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": STANDARD.encode(b) } });
    q.images.iter().map(picture).chain([json!({ "type": "text", "text": q.text })]).collect()
}

/// Reads what the command has printed.
fn heard(said: &str, err: &str, pictures: bool, code: Option<i32>) -> Result<Raw> {
    let r: Option<Value> = if pictures {
        let lines = js::trim(said).split('\n').map(|l| serde_json::from_str::<Value>(&js::mend(l))).collect::<Result<Vec<_>, _>>()?;
        lines.into_iter().find(|x| x["type"] == "result")
    } else {
        Some(serde_json::from_str(&js::mend(said))?)
    };
    let r = r.unwrap_or(json!({ "is_error": true }));
    if r["is_error"].as_bool().unwrap_or(false) {
        let ended = || format!("claude ended with code {}", code.map_or("null".into(), |c| c.to_string()));
        let why = [r["result"].as_str().unwrap_or(""), err].into_iter().find(|t| !t.is_empty()).map_or_else(ended, String::from);
        let why = js::slice(&why, 0, 300);
        return Err(Error { text: why.into(), last: HOPELESS.is_match(why) });
    }
    let used = |k: &str| r["usage"][k].as_u64().unwrap_or(0);
    let cached = used("cache_read_input_tokens");
    let text = match &r["structured_output"] {
        Value::Null => r["result"].as_str().unwrap_or("").to_string(),
        data => data.to_string(),
    };
    Ok(Raw {
        text,
        input: used("input_tokens") + cached + used("cache_creation_input_tokens"),
        output: used("output_tokens"),
        cached,
        wrote: 0,
        cost: r["total_cost_usd"].as_f64(),
    })
}

// ------------------------------------------ everyone else: the OpenAI style of server

struct Server {
    provider: String,
    name: String,
    base: String,
    /// the setting that holds the key, empty if none is needed
    key: &'static str,
}

impl Server {
    fn new(provider: &str, name: &str) -> Self {
        let (base, key) = match provider {
            "openai" => ("https://api.openai.com/v1".into(), "OPENAI_API_KEY"),
            "gemini" => ("https://generativelanguage.googleapis.com/v1beta/openai".into(), "GEMINI_API_KEY"),
            "openrouter" => ("https://openrouter.ai/api/v1".into(), "OPENROUTER_API_KEY"),
            "ollama" => (format!("{}/v1", setting("OLLAMA_HOST").unwrap_or_else(|| "http://127.0.0.1:11434".into())), ""),
            _ => (setting("PACENOTE_BASE_URL").unwrap_or_default(), "PACENOTE_API_KEY"),
        };
        Server { provider: provider.into(), name: name.into(), base, key }
    }

    async fn ask(&self, q: &Question) -> Result<Raw> {
        static WEB: LazyLock<Result<reqwest::Client>> = LazyLock::new(|| net::client(reqwest::Client::builder));
        if self.base.is_empty() {
            return Err(Error::last("Set PACENOTE_BASE_URL to the address of your server."));
        }
        let key = if self.key.is_empty() { None } else { setting(self.key) };
        if !self.key.is_empty() && key.is_none() && self.provider != "custom" {
            return Err(Error::last(format!("Set {} to use {}.", self.key, self.provider)));
        }
        let mut send = WEB.clone()?.post(format!("{}/chat/completions", self.base)).json(&self.body(q));
        if let Some(key) = key {
            send = send.bearer_auth(key);
        }
        let res = send.send().await.map_err(|e| Error::new(format!("{}: {}", self.provider, chain(&e))))?;
        let status = res.status().as_u16();
        let good = res.status().is_success();
        let body: Value = serde_json::from_str(&js::mend(&res.text().await.unwrap_or_default())).unwrap_or_default();
        if !good {
            let why = body["error"]["message"].as_str().filter(|m| !m.is_empty()).map_or_else(|| status.to_string(), String::from);
            return Err(Error { text: format!("{}: {why}", self.provider), last: status < 500 && status != 429 && status != 408 });
        }
        let used = |v: &Value| v.as_u64().unwrap_or(0);
        let usage = &body["usage"];
        Ok(Raw {
            text: THOUGHTS.replace(body["choices"][0]["message"]["content"].as_str().unwrap_or(""), "").into_owned(),
            input: used(&usage["prompt_tokens"]),
            output: used(&usage["completion_tokens"]),
            cached: used(&usage["prompt_tokens_details"]["cached_tokens"]),
            wrote: 0,
            cost: None,
        })
    }

    fn body(&self, q: &Question) -> Value {
        let picture =
            |b: &Vec<u8>| json!({ "type": "image_url", "image_url": { "url": format!("data:image/png;base64,{}", STANDARD.encode(b)) } });
        let user = if q.images.is_empty() {
            json!(q.text)
        } else {
            q.images.iter().map(picture).chain([json!({ "type": "text", "text": q.text })]).collect()
        };
        let mut body =
            json!({ "model": self.name, "messages": [{ "role": "system", "content": q.system }, { "role": "user", "content": user }] });
        if let Some(schema) = &q.schema {
            body["response_format"] = json!({ "type": "json_schema", "json_schema": { "name": "answer", "schema": schema } });
        }
        body
    }
}

/// An error with its causes. Only the last one says what really happened, such as "connection refused".
fn chain(e: &dyn std::error::Error) -> String {
    let mut text = e.to_string();
    let mut next = e.source();
    while let Some(cause) = next {
        text = format!("{text}: {cause}");
        next = cause.source();
    }
    text
}
