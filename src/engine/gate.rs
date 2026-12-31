//! The gate: somebody is asked about every request of a page before it leaves the computer.
//!
//! The browser holds a request back until there is a word about it. In Chrome the frames of other websites and the
//! workers are programs of their own, so each of them has to wait until it has the same gate.

use std::collections::{HashMap, HashSet};
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, join_all};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};

use super::wire::{Reply, Wire};
use super::{lock, shown, text};
use crate::types::{Error, Result};

/// A request that wants to leave the computer
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Asks {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    /// What is sent along. An empty text means that the browser does not say what it is.
    pub body: Option<String>,
    /// what it is for, in the words of the browser: `Document`, `Script`, `XHR`, `Fetch`, `Image`, `Ping` ..
    pub kind: String,
    /// It is the page itself that goes to this address, not a frame in it.
    pub main: bool,
}

/// What the gate says about a request
#[derive(Clone, Debug, PartialEq)]
pub enum Word {
    /// It may leave.
    Go,
    /// It stays here. To the page it looks as if there were no network.
    Stop,
    /// It stays here, and the page gets this answer. The browser believes all of it, also a `set-cookie`.
    Answer { status: u16, headers: Vec<(String, String)>, body: Vec<u8> },
}

/// Is asked about every request of a page before it leaves, also about each step of a redirect.
pub type Gate = Arc<dyn Fn(Asks) -> BoxFuture<'static, Word> + Send + Sync>;

/// Runs before every script of a sealed page, also in its frames and workers.
const SEAL: &str = concat!("(", include_str!("../../js/seal.js"), ")()");
/// The same for the workers of a frame of another website
const SEAL_INNER: &str = concat!("(", include_str!("../../js/seal.js"), ")(true)");

/// So many milliseconds a page may take for its end.
const LAST: u64 = 5000;

/// Stands at the gate of one page and brings every request to the one who decides.
pub(super) struct Porter {
    gate: Option<Gate>,
    sealed: bool,
    light: bool,
    /// what the browser says to websites when they ask for its name, if that is not the usual thing
    agent: Option<String>,
    wire: Wire,
    /// the page, as the browser calls it
    target: String,
    /// its frames of other websites and its workers: the session of each, and what it is
    others: Mutex<HashMap<String, String>>,
    /// who waits for a word: the session and the number of the request. Nothing at all once the gate is shut.
    held: Mutex<Option<HashSet<(String, String)>>>,
    /// why the page itself could not go to another address
    turned: Mutex<Option<&'static str>>,
}

impl Porter {
    pub fn new(gate: Option<Gate>, sealed: bool, light: bool, agent: Option<String>, wire: Wire, target: String) -> Arc<Porter> {
        let held = Mutex::new(Some(HashSet::new()));
        Arc::new(Porter { gate, sealed, light, agent, wire, target, others: Mutex::default(), held, turned: Mutex::default() })
    }

    /// Puts the gate up in one session. All of it has to be there before anything loads.
    /// `inner`: it belongs to a frame of another website.
    pub async fn stand(&self, session: &str, kind: &str, inner: bool) -> Result<()> {
        // The requests of a worker come to the gate of its page, so there some of this does not exist.
        let frame = matches!(kind, "page" | "iframe");
        let mut patterns = vec![json!({ "urlPattern": "*", "requestStage": "Request" })];
        if self.sealed && !self.light {
            patterns
                .extend(["Document", "Other"].map(|kind| json!({ "urlPattern": "*", "resourceType": kind, "requestStage": "Response" })));
        }
        let mut all = vec![("Fetch.enable", json!({ "patterns": patterns, "handleAuthRequests": self.sealed && !self.light }), frame)];
        if !self.light {
            let mut params = json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true });
            if self.sealed {
                // These two belong to all pages of a website together, so also to the tabs of a person. They stay untouched.
                params["filter"] = json!([{ "type": "service_worker", "exclude": true }, { "type": "shared_worker", "exclude": true }, {}]);
            }
            all.push(("Target.setAutoAttach", params, frame));
        }
        if let Some(agent) = &self.agent {
            all.push(("Network.setUserAgentOverride", json!({ "userAgent": agent }), frame));
        }
        if self.sealed && !self.light {
            // A worker of the website that stands between the page and the network would send what it likes.
            all.push(("Network.enable", json!({}), frame));
            all.push(("Network.setBypassServiceWorker", json!({ "bypass": true }), frame));
        }
        if self.sealed && frame {
            all.push(("Page.enable", json!({}), true));
            all.push(("Page.addScriptToEvaluateOnNewDocument", json!({ "source": SEAL, "runImmediately": true }), true));
        }
        if self.sealed && frame && !self.light {
            all.push(("Page.setPrerenderingAllowed", json!({ "isAllowed": false }), false));
            all.push(("Page.setInterceptFileChooserDialog", json!({ "enabled": true }), false));
        }
        if self.sealed && kind != "iframe" {
            // In a page this is a trial: a browser that does not understand the script would not say so later.
            all.push(("Runtime.evaluate", json!({ "expression": if inner { SEAL_INNER } else { SEAL } }), true));
        }
        let answers = join_all(all.iter().map(|(method, params, _)| self.wire.send(method, params.clone(), Some(session), 30_000))).await;
        for (answer, (.., must)) in answers.into_iter().zip(&all) {
            match answer {
                Err(e) if *must => return Err(e),
                Ok(r) if !r["exceptionDetails"].is_null() => return Err(Error::new("this browser is too old for a page that is sealed")),
                _ => {}
            }
        }
        Ok(())
    }

    /// Hears what happens in one of the sessions of the page.
    pub fn hear(self: &Arc<Self>, session: &str, method: &str, p: &Value) -> Reply {
        match method {
            "Fetch.requestPaused" if p["responseStatusCode"].is_null() && p["responseErrorReason"].is_null() => {
                return self.leaves(session, p);
            }
            "Fetch.requestPaused" => return self.arrives(session, p),
            "Page.javascriptDialogOpening" if self.sealed => {
                return Some(("Page.handleJavaScriptDialog", json!({ "accept": text(&p["type"]) == "beforeunload" })));
            }
            // Nobody is asked for a name and a password by a page they do not see.
            "Fetch.authRequired" => {
                let word = if p["authChallenge"]["source"] == "Proxy" { "Default" } else { "CancelAuth" };
                let answer = json!({ "requestId": p["requestId"], "authChallengeResponse": { "response": word } });
                return Some(("Fetch.continueWithAuth", answer));
            }
            "Target.attachedToTarget" => self.adopt(session, text(&p["sessionId"]), text(&p["targetInfo"]["type"])),
            "Target.detachedFromTarget" => {
                let child = text(&p["sessionId"]);
                lock(&self.others).remove(child);
                self.wire.forget(child);
            }
            _ => {}
        }
        None
    }

    /// A frame of another website or a worker has begun. It waits until it has the gate, and without one it never runs.
    fn adopt(self: &Arc<Self>, parent: &str, child: &str, kind: &str) {
        if self.sealed && !matches!(kind, "iframe" | "worker") {
            return self.wire.post("Target.detachFromTarget", json!({ "sessionId": child }), Some(parent));
        }
        let (porter, child, kind) = (Arc::clone(self), child.to_string(), kind.to_string());
        let inner = lock(&self.others).contains_key(parent);
        lock(&self.others).insert(child.clone(), kind.clone());
        let (ear, ours) = (Arc::clone(self), child.clone());
        self.wire.listen(&child, move |method, p| ear.hear(&ours, method, p));
        tokio::spawn(async move {
            let ready = porter.stand(&child, &kind, inner).await.is_ok();
            // Once the gate is shut nobody begins any more.
            if ready && lock(&porter.held).is_some() {
                porter.wire.post("Runtime.runIfWaitingForDebugger", Value::Null, Some(&child));
            }
        });
    }

    /// A request wants to leave. It is held back until there is a word about it.
    fn leaves(self: &Arc<Self>, session: &str, p: &Value) -> Reply {
        let (id, r, document) = (text(&p["requestId"]).to_string(), &p["request"], text(&p["resourceType"]) == "Document");
        let main = document && text(&p["frameId"]) == self.target;
        let (method, url) = (text(&r["method"]).to_string(), text(&r["url"]).to_string());
        let scheme = url.split(':').next().unwrap_or_default();
        let here = matches!(scheme, "blob" | "data" | "about");
        let web = matches!(scheme, "http" | "https");
        let mut held = lock(&self.held);
        let Some(all) = held.as_mut() else { return Some(stop(&id, document)) };
        // What never leaves the page needs no word, and a sealed page starts no other programs.
        if self.sealed && !here && !web {
            return Some(stop(&id, document));
        }
        let Some(gate) = self.gate.clone().filter(|_| !here) else { return Some(go(&id)) };
        all.insert((session.to_string(), id.clone()));
        let headers = r["headers"].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), text(v).to_string())).collect();
        let more = r["hasPostData"] == true || !matches!(method.as_str(), "GET" | "HEAD");
        let body = r["postData"].as_str().or(more.then_some("")).map(str::to_string);
        let asks = Asks { method, url, headers, body, kind: text(&p["resourceType"]).to_string(), main };
        let (porter, session) = (Arc::clone(self), session.to_string());
        tokio::spawn(async move {
            // Whoever crashes while deciding has not said yes.
            let word = AssertUnwindSafe(async { gate(asks).await }).catch_unwind().await.unwrap_or(Word::Stop);
            if main && word == Word::Stop {
                *lock(&porter.turned) = Some("was not opened, because the gate stopped it");
            }
            porter.tell(session, id, document, word).await;
        });
        None
    }

    async fn tell(&self, session: String, id: String, document: bool, word: Word) {
        let key = (session, id);
        if !lock(&self.held).as_mut().is_some_and(|all| all.remove(&key)) {
            return;
        }
        let (session, id) = key;
        let (method, params) = match word {
            Word::Go => go(&id),
            Word::Stop => stop(&id, document),
            Word::Answer { status, headers, body } => answer(&id, status, headers, &body),
        };
        if self.wire.send(method, params, Some(&session), 30_000).await.is_err() {
            let (method, params) = stop(&id, document);
            self.wire.post(method, params, Some(&session));
        }
    }

    /// Something has arrived. A sealed page takes no files and no rules for loading pages ahead.
    fn arrives(self: &Arc<Self>, session: &str, p: &Value) -> Reply {
        let head = |name: &str| {
            let all = p["responseHeaders"].as_array().into_iter().flatten();
            all.filter(|h| text(&h["name"]).eq_ignore_ascii_case(name)).map(|h| text(&h["value"]).trim().to_lowercase()).next_back()
        };
        let (id, main) = (text(&p["requestId"]), text(&p["frameId"]) == self.target);
        let mime = head("content-type").unwrap_or_default();
        let moved = p["responseStatusCode"].as_u64().is_some_and(|n| (300..400).contains(&n));
        if moved && head("location").is_some_and(|to| elsewhere(&to)) {
            return Some(stop(id, true));
        }
        if moved || text(&p["resourceType"]) != "Document" {
            return Some(if mime.starts_with("application/speculationrules") { stop(id, false) } else { go(id) });
        }
        if head("content-disposition").is_some_and(|d| !d.starts_with("inline")) || !(mime.is_empty() || shown(&mime)) {
            return Some(self.file(id, main));
        }
        let enter = enter(id, p);
        if !mime.is_empty() && !mime.starts_with("text/plain") {
            return Some(enter);
        }
        // The website does not say what this is, or only that it is a text. Then the browser looks at the first bytes,
        // and it may find a file. So we look before it does.
        let (porter, session, id) = (Arc::clone(self), session.to_string(), id.to_string());
        tokio::spawn(async move {
            let got =
                porter.wire.send("Fetch.getResponseBody", json!({ "requestId": id }), Some(&session), 30_000).await.unwrap_or_default();
            let body: String = text(&got["body"]).chars().take(2000).collect();
            let start = if got["base64Encoded"] == true { STANDARD.decode(&body).unwrap_or_default() } else { body.into_bytes() };
            let file = start.first() == Some(&b'%') || start.iter().any(|b| matches!(b, 0..=8 | 11 | 14..=26 | 28..=31));
            let (method, params) = if file { porter.file(&id, main) } else { enter };
            porter.wire.post(method, params, Some(&session));
        });
        None
    }

    fn file(&self, id: &str, main: bool) -> (&'static str, Value) {
        if main {
            *lock(&self.turned) = Some("is a file to download, not a web page");
        }
        stop(id, true)
    }

    /// Why the page could not go where it wanted, if that was our doing
    pub fn turned(&self) -> Option<&'static str> {
        lock(&self.turned).take()
    }

    /// Nothing leaves any more, also not what still waits for a word. When this is done, the page can be closed.
    ///
    /// The gate goes down a moment before the page is gone. In that moment the browser switches the scripts on again, and it lets
    /// the workers go that were waiting. So everything that could still send something has to end while the gate stands.
    pub async fn shut(&self, session: &str) {
        for (session, id) in lock(&self.held).take().unwrap_or_default() {
            let (method, params) = stop(&id, true);
            self.wire.post(method, params, Some(&session));
        }
        if !self.light {
            // A page that does not answer any more must not hold up the end for ever.
            let _ = timeout(Duration::from_millis(LAST), self.clear(session)).await;
        }
    }

    /// Ends its scripts, then its workers, and at last the page itself.
    async fn clear(&self, session: &str) {
        let page = [session.to_string()];
        let pages = [&self.sessions("iframe")[..], &page].concat();
        let ask = async |method: &str, params: Value| {
            join_all(pages.iter().map(|s| self.wire.send(method, params.clone(), Some(s), 2000))).await;
        };
        ask("Performance.enable", json!({})).await;
        // Without scripts nothing new begins, and nobody can object to what follows.
        ask("Emulation.setScriptExecutionDisabled", json!({ "value": true })).await;
        pages.iter().for_each(|s| self.halt(s));
        // Without their page the workers would live on for up to three seconds, and nobody would hear of them. So they end first.
        let mut told = HashSet::new();
        while self.working(&pages).await {
            self.sessions("worker").iter().filter(|w| told.insert(w.to_string())).for_each(|w| self.finish(w));
            sleep(Duration::from_millis(10)).await;
        }
        // The page leaves by itself, together with all that belongs to it. If the browser is sent elsewhere instead, it lets
        // the old page live on beside the new one for a moment.
        ask("Page.stopLoading", json!({})).await;
        ask("Runtime.evaluate", json!({ "expression": "location.replace('about:blank')" })).await;
        while !self.empty(session).await || self.working(&page).await {
            sleep(Duration::from_millis(10)).await;
        }
        // What was sent a moment ago still has to find the gate.
        sleep(Duration::from_millis(50)).await;
    }

    /// Has the page left for the empty one, and all that belonged to it with it? Or is it gone altogether?
    async fn empty(&self, session: &str) -> bool {
        match self.wire.send("Runtime.evaluate", json!({ "expression": "location.href" }), Some(session), LAST).await {
            Ok(here) => here["result"]["value"] == "about:blank" && lock(&self.others).is_empty(),
            Err(_) => true,
        }
    }

    /// Does a worker still live? One that is off our list can go on for seconds, so the browser is asked how many there are.
    async fn working(&self, pages: &[String]) -> bool {
        let all = join_all(pages.iter().map(|s| self.wire.send("Performance.getMetrics", json!({}), Some(s), LAST))).await;
        let live = |r: &Value| {
            let all = r["metrics"].as_array().into_iter().flatten();
            all.filter(|m| m["name"] == "WorkerGlobalScopes").any(|m| m["value"].as_f64() > Some(0.0))
        };
        all.iter().any(Result::is_ok) && (!self.sessions("worker").is_empty() || all.iter().flatten().any(live))
    }

    /// Stops a script that runs in circles. The order counts for the next script too, so there has to be one.
    fn halt(&self, session: &str) {
        self.wire.post("Runtime.terminateExecution", json!({}), Some(session));
        self.wire.post("Runtime.evaluate", json!({ "expression": "0" }), Some(session));
    }

    /// Ends a worker, whatever it is doing.
    fn finish(&self, worker: &str) {
        self.halt(worker);
        self.wire.post("Runtime.evaluate", json!({ "expression": "close()" }), Some(worker));
    }

    /// The sessions of its frames of other websites, or of its workers
    fn sessions(&self, kind: &str) -> Vec<String> {
        lock(&self.others).iter().filter(|(_, k)| *k == kind).map(|(session, _)| session.clone()).collect()
    }

    /// The page is gone, and so are all that belonged to it.
    pub fn leave(&self) {
        for (child, _) in lock(&self.others).drain() {
            self.wire.forget(&child);
        }
    }
}

/// Is this an address for another program of this computer, such as `mailto:`?
fn elsewhere(url: &str) -> bool {
    let name =
        |s: &str| s.starts_with(|c: char| c.is_ascii_alphabetic()) && s.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c));
    url.split_once(':').is_some_and(|(scheme, _)| name(scheme) && !matches!(scheme, "http" | "https"))
}

fn go(id: &str) -> (&'static str, Value) {
    ("Fetch.continueRequest", json!({ "requestId": id }))
}

/// Lets a document into a sealed page. The browser itself then opens no windows from it, saves no files and shows no dialogs,
/// also where our script cannot look. And it sends no reports about the page, which it would do long after the page is closed.
fn enter(id: &str, p: &Value) -> (&'static str, Value) {
    if p["responseStatusCode"].is_null() {
        return go(id);
    }
    let reports = |h: &Value| ["reporting-endpoints", "report-to", "nel"].iter().any(|name| text(&h["name"]).eq_ignore_ascii_case(name));
    let mut headers: Vec<_> = p["responseHeaders"].as_array().into_iter().flatten().filter(|h| !reports(h)).cloned().collect();
    headers.push(json!({ "name": "Content-Security-Policy", "value": "sandbox allow-scripts allow-same-origin allow-forms" }));
    ("Fetch.continueResponse", json!({ "requestId": id, "responseCode": p["responseStatusCode"], "responseHeaders": headers }))
}

/// An app that is offline waits, while one that is refused may sign the person out. A document that is stopped leaves the page as it is.
fn stop(id: &str, document: bool) -> (&'static str, Value) {
    let why = if document { "Aborted" } else { "InternetDisconnected" };
    ("Fetch.failRequest", json!({ "requestId": id, "errorReason": why }))
}

fn answer(id: &str, status: u16, headers: Vec<(String, String)>, body: &[u8]) -> (&'static str, Value) {
    // The body is not packed any more, and it may have another length than the real one.
    let packing = |name: &str| ["content-encoding", "content-length", "transfer-encoding"].iter().any(|n| n.eq_ignore_ascii_case(name));
    let headers: Vec<_> = headers.iter().filter(|(k, _)| !packing(k)).map(|(k, v)| json!({ "name": k, "value": v })).collect();
    let body = STANDARD.encode(body);
    ("Fetch.fulfillRequest", json!({ "requestId": id, "responseCode": status, "responseHeaders": headers, "body": body }))
}
