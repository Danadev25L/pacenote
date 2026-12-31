//! The browser. Finds or starts Lightpanda (or Chrome, if asked) and drives it
//! over the Chrome DevTools Protocol. No Puppeteer, no Playwright.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::Duration;

use base64::Engine as _;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, TryAcquireError};
use tokio::time::{Instant, sleep};
use tokio_util::sync::CancellationToken;

use crate::guard::whole;
use crate::js;
use crate::types::{Error, Kind, Node, Result, Snap, Where};

mod find;
mod gate;
mod start;
mod wire;

pub use find::{find_chrome, find_lightpanda, has_lightpanda, install_lightpanda};
use gate::Porter;
pub use gate::{Asks, Gate, Word};
use start::Keeper;
use wire::{Reply, Wire, gone};

pub const LIGHTPANDA_VERSION: &str = "1.0.11";

/// Tells a person what is going on
pub type Say = Arc<dyn Fn(&str) + Send + Sync>;

/// Which browser. As a text it is `lightpanda` or `chrome`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    #[default]
    Lightpanda,
    Chrome,
}

impl Engine {
    pub fn as_str(self) -> &'static str {
        match self {
            Engine::Lightpanda => "lightpanda",
            Engine::Chrome => "chrome",
        }
    }
}

impl std::fmt::Display for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for Engine {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        match s {
            "lightpanda" => Ok(Engine::Lightpanda),
            "chrome" => Ok(Engine::Chrome),
            _ => Err(Error::new(format!("Unknown browser \"{s}\". Use lightpanda or chrome."))),
        }
    }
}

/// How to start a browser
#[derive(Clone)]
pub struct Launch {
    /// without one: what `PACENOTE_ENGINE` says, or else Lightpanda
    pub browser: Option<Engine>,
    /// the program, if it is not at one of the usual places
    pub path: Option<PathBuf>,
    /// download Lightpanda if it is missing
    pub install: bool,
    /// How long to wait for that download. After this time the start fails, but the download goes on for the next one.
    pub patience: Option<Duration>,
    /// more arguments for the program
    pub args: Vec<String>,
    pub say: Option<Say>,
    /// show the window (Chrome only)
    pub show: bool,
    /// How many pages may be open at once, 64 if not set. More than that wait until one is closed.
    /// (Lightpanda alone would stop at 16. Chrome has no limit unless you set one.)
    pub pages: Option<usize>,
}

impl Default for Launch {
    fn default() -> Self {
        Launch { browser: None, path: None, install: true, patience: None, args: Vec::new(), say: None, show: false, pages: None }
    }
}

/// How to open a page
#[derive(Clone, Default)]
pub struct Open {
    /// a saved sign-in, from `save_state`
    pub state: Option<Value>,
    /// scripts that run in the page before our reader
    pub before: Vec<String>,
    /// scripts that run in the page after our reader
    pub after: Vec<String>,
    /// read only what the page itself says, without any guesses
    pub plain: bool,
    /// Is asked about every request before it leaves the computer. In Chrome some things go around it, unless the page is `sealed`.
    pub gate: Option<Gate>,
    /// Nothing leaves that the gate has not seen: no sockets, no new windows, nothing at the moment the page closes.
    /// No files arrive either, and what the page writes into its storage is only seen by the page itself.
    /// (In Lightpanda such a page has no frames.)
    pub sealed: bool,
    /// Is added to the name with which the browser introduces itself to websites (`User-Agent`): "Crowfly/1.0"
    pub agent: Option<String>,
}

/// One request that the scripts of a page have made
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    pub id: String,
    pub method: String,
    pub url: String,
    /// what the site answered, if it has answered
    pub status: Option<u16>,
    /// the kind of the answer, such as `application/json`
    pub mime: String,
    pub failed: bool,
}

/// How long to wait for a page to become calm
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settle {
    /// give up after so many milliseconds
    pub timeout: u64,
    /// so many milliseconds without a change count as calm
    pub idle: u64,
    /// a new page is about to load, so wait for that first
    pub load: bool,
}

impl Default for Settle {
    fn default() -> Self {
        Settle { timeout: 6000, idle: 120, load: false }
    }
}

/// Nobody of us stops in the middle of a change, so a lock is fine even after somebody else has crashed.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A running browser. A cheap handle: clones are the same browser.
#[derive(Clone)]
pub struct Browser(Arc<Host>);

struct Host {
    kind: Engine,
    url: String,
    /// only for a browser that we started
    keeper: Option<Keeper>,
    /// how many pages may be open at once
    max: usize,
    places: Arc<Semaphore>,
    open: Mutex<HashMap<u64, Weak<Tab>>>,
    last: AtomicU64,
}

impl Browser {
    fn new(kind: Engine, url: String, keeper: Option<Keeper>, places: Option<usize>) -> Browser {
        let max = places.unwrap_or(Semaphore::MAX_PERMITS).min(Semaphore::MAX_PERMITS);
        Browser(Arc::new(Host {
            kind,
            url,
            keeper,
            max,
            places: Arc::new(Semaphore::new(max)),
            open: Mutex::default(),
            last: AtomicU64::new(0),
        }))
    }

    /// Starts a browser of its own on a free local port.
    pub async fn launch(o: Launch) -> Result<Browser> {
        let s = start::start(o).await?;
        Ok(Browser::new(s.kind, s.url, Some(s.keeper), s.places))
    }

    /// Uses a browser that is already running, such as a Lightpanda cloud address.
    pub fn connect(url: &str, kind: Engine) -> Browser {
        Browser::new(kind, url.to_string(), None, None)
    }

    pub fn kind(&self) -> Engine {
        self.0.kind
    }

    /// The address of its DevTools
    pub fn url(&self) -> &str {
        &self.0.url
    }

    /// The number of its process, if we have started it
    pub fn pid(&self) -> Option<u32> {
        self.0.keeper.as_ref()?.pid
    }

    /// Has the program ended? Then nothing can be done with it any more, and somebody has to start a new one.
    pub fn gone(&self) -> bool {
        self.0.keeper.as_ref().is_some_and(Keeper::gone)
    }

    /// How many pages are open right now
    pub fn pages(&self) -> usize {
        lock(&self.0.open).len()
    }

    /// Every page gets its own connection and its own cookies. If all places are taken, it waits until a page is closed.
    pub async fn new_page(&self, o: Open) -> Result<Page> {
        let place = self.place().await?;
        let tab = Tab::connect(self.clone(), &o, place).await?;
        // Whatever goes wrong now: dropping the page closes it.
        tab.prepare(o).await?;
        Ok(Page(tab))
    }

    /// Whoever comes first gets the next free place.
    async fn place(&self) -> Result<OwnedSemaphorePermit> {
        let places = &self.0.places;
        match Arc::clone(places).try_acquire_owned() {
            Ok(place) => return Ok(place),
            Err(TryAcquireError::Closed) => return Err(gone()),
            Err(TryAcquireError::NoPermits) => {}
        }
        let wait = Arc::clone(places).acquire_owned();
        tokio::pin!(wait);
        tokio::select! {
            place = &mut wait => return place.map_err(|_| gone()),
            () = sleep(Duration::from_secs(10)) => {}
        }
        let max = self.0.max;
        eprintln!("Warning: All {max} pages are in use, so new_page() waits until one is closed. Launch {{ pages }} allows more.");
        wait.await.map_err(|_| gone())
    }

    /// Closes all pages, and ends the program if we have started it.
    pub async fn close(&self) {
        self.0.places.close();
        let open: Vec<_> = lock(&self.0.open).values().filter_map(Weak::upgrade).collect();
        futures_util::future::join_all(open.iter().map(|tab| tab.close())).await;
        if let Some(keeper) = &self.0.keeper {
            keeper.stop().await;
        }
    }
}

/// What a browser can show as text. Of anything else there is nothing to read.
fn shown(mime: &str) -> bool {
    let mime = mime.to_lowercase();
    ["html", "xml", "json", "javascript"].iter().any(|kind| mime.contains(kind)) || mime.starts_with("text/plain")
}

/// What we have heard about a page so far
struct Seen {
    status: Option<u16>,
    /// the kind of the document, such as `text/html`
    mime: String,
    /// what the website said about the document
    headers: Value,
    /// the frame that is the page itself
    main: String,
    requests: VecDeque<Request>,
    errors: VecDeque<String>,
    visited: Vec<String>,
    /// how many documents there were
    docs: u64,
    /// the requests that are still running, and the frames that have asked for another page
    busy: HashSet<String>,
    /// when a request began or ended the last time
    quiet: Option<Instant>,
    /// the next numbers for elements and for texts
    next: [u64; 2],
}

impl Seen {
    fn new() -> Seen {
        Seen {
            status: None,
            mime: String::new(),
            headers: Value::Null,
            main: String::new(),
            requests: VecDeque::new(),
            errors: VecDeque::new(),
            visited: Vec::new(),
            docs: 0,
            busy: HashSet::new(),
            quiet: None,
            next: [1, 1_000_000],
        }
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.as_object()?.iter().find(|(k, _)| k.eq_ignore_ascii_case(name))?.1.as_str()
    }

    /// Milliseconds since the last request began or ended
    fn quiet_for(&self) -> u128 {
        self.quiet.map_or(u128::MAX, |t| t.elapsed().as_millis())
    }

    fn hear(&mut self, method: &str, p: &Value) -> Reply {
        let id = p["requestId"].as_str().unwrap_or_default();
        let is = |kinds: &[&str]| p["type"].as_str().is_some_and(|t| kinds.iter().any(|k| k.eq_ignore_ascii_case(t)));
        match method {
            "Page.frameNavigated" if text(&p["frame"]["parentId"]).is_empty() => {
                self.docs += 1;
                self.busy.clear();
                let url = text(&p["frame"]["url"]);
                if !url.is_empty() && url != "about:blank" {
                    self.visited.push(url.to_string());
                }
            }
            // The page has asked for another one. On a busy computer it takes a while until the browser begins to load that,
            // and until then nothing else would show that the click has done something.
            "Page.frameRequestedNavigation" if p["disposition"] == "currentTab" => {
                self.busy.insert(text(&p["frameId"]).to_string());
                self.quiet = Some(Instant::now());
            }
            "Page.frameNavigated" => _ = self.busy.remove(text(&p["frame"]["id"])),
            "Page.frameStoppedLoading" | "Page.frameDetached" => _ = self.busy.remove(text(&p["frameId"])),
            "Network.requestWillBeSent" => {
                if is(&["Document"]) {
                    self.busy.remove(text(&p["frameId"]));
                }
                if is(&["XHR", "Fetch", "Document", "Script", "Stylesheet"]) {
                    self.busy.insert(id.to_string());
                    self.quiet = Some(Instant::now());
                }
                if is(&["XHR", "Fetch"]) {
                    let (method, url) = (text(&p["request"]["method"]).to_string(), text(&p["request"]["url"]).to_string());
                    keep(&mut self.requests, Request { id: id.to_string(), method, url, ..Default::default() }, 200);
                }
            }
            "Network.responseReceived" => self.answered(id, is(&["Document"]), text(&p["frameId"]), &p["response"]),
            "Network.loadingFailed" | "Network.loadingFinished" => {
                if let Some(r) = self.requests.iter_mut().find(|r| r.id == id && method.ends_with("Failed")) {
                    r.failed = true;
                }
                self.busy.remove(id);
                self.quiet = Some(Instant::now());
            }
            "Runtime.exceptionThrown" => {
                let e = &p["exceptionDetails"];
                let said = [&e["exception"]["description"], &e["text"]].map(text).into_iter().find(|t| !t.is_empty()).unwrap_or("error");
                keep(&mut self.errors, js::slice(said.split('\n').next().unwrap_or_default(), 0, 200).to_string(), 50);
            }
            "Page.javascriptDialogOpening" => return Some(("Page.handleJavaScriptDialog", json!({ "accept": true }))),
            _ => {}
        }
        None
    }

    fn answered(&mut self, id: &str, document: bool, frame: &str, r: &Value) {
        let status = r["status"].as_f64().map(|n| n as u16);
        if let Some(q) = self.requests.iter_mut().find(|q| q.id == id) {
            (q.status, q.mime) = (status, text(&r["mimeType"]).to_string());
        }
        // The first document belongs to the page itself, the others to frames in it.
        if document && self.main.is_empty() {
            self.main = frame.to_string();
        }
        if document && self.main == frame {
            self.status = status;
            self.headers = r["headers"].clone();
            let mime = Some(text(&r["mimeType"])).filter(|m| !m.is_empty());
            let said = self.header("content-type").unwrap_or_default();
            self.mime = mime.unwrap_or_else(|| js::trim(said.split(';').next().unwrap_or_default())).to_string();
        }
    }
}

/// Adds something to a list that never gets longer than `max`.
fn keep<T>(list: &mut VecDeque<T>, one: T, max: usize) {
    list.push_back(one);
    if list.len() > max {
        list.pop_front();
    }
}

/// The text in a value, or nothing
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

/// Values as the arguments of a call in JavaScript
fn arguments(args: &Value) -> String {
    let all: Vec<_> = args.as_array().into_iter().flatten().map(Value::to_string).collect();
    all.join(",")
}

/// The scripts that run inside the page. Each file is one function.
const GAPS: &str = concat!("(", include_str!("../js/gaps.js"), ")()");
const READER: &str = concat!("(", include_str!("../js/inpage.js"), ")()");
const PLAIN: &str = concat!("(", include_str!("../js/plain.js"), ")()");

/// One open page. A cheap handle: clones are the same page.
#[derive(Clone)]
pub struct Page(Arc<Tab>);

struct Tab {
    browser: Browser,
    no: u64,
    plain: bool,
    sealed: bool,
    wire: Wire,
    seen: Arc<Mutex<Seen>>,
    /// its session, and the browser context that holds its cookies
    session: OnceLock<String>,
    context: OnceLock<String>,
    gate: OnceLock<Arc<Porter>>,
    /// cancelled with a reason as long as nothing may be done with the page
    stop: Mutex<(CancellationToken, String)>,
    place: Mutex<Option<OwnedSemaphorePermit>>,
    over: AtomicBool,
}

impl Tab {
    async fn connect(browser: Browser, o: &Open, place: OwnedSemaphorePermit) -> Result<Arc<Tab>> {
        let wire = Wire::open(browser.url(), 6).await?;
        let no = browser.0.last.fetch_add(1, Ordering::Relaxed);
        let tab = Arc::new(Tab {
            browser,
            no,
            plain: o.plain,
            sealed: o.sealed,
            wire,
            seen: Arc::new(Mutex::new(Seen::new())),
            session: OnceLock::new(),
            context: OnceLock::new(),
            gate: OnceLock::new(),
            stop: Mutex::default(),
            place: Mutex::new(Some(place)),
            over: AtomicBool::new(false),
        });
        lock(&tab.browser.0.open).insert(no, Arc::downgrade(&tab));
        Ok(tab)
    }

    async fn prepare(&self, o: Open) -> Result<()> {
        let light = self.browser.kind() == Engine::Lightpanda;
        let ask = async |method: &str, params: Value| self.wire.send(method, params, None, 30_000).await;
        // If our program is killed, its pages must not go on without us.
        let alone = if light { json!({}) } else { json!({ "disposeOnDetach": true }) };
        let context = text(&ask("Target.createBrowserContext", alone).await?["browserContextId"]).to_string();
        let context = self.context.get_or_init(|| context);
        let target = ask("Target.createTarget", json!({ "url": "about:blank", "browserContextId": context })).await?;
        let session = ask("Target.attachToTarget", json!({ "targetId": target["targetId"], "flatten": true })).await?;
        let session = self.session.get_or_init(|| text(&session["sessionId"]).to_string());
        let agent = match &o.agent {
            Some(name) => {
                let usual = self.send("Runtime.evaluate", json!({ "expression": "navigator.userAgent" }), 30_000).await?;
                let agent = format!("{} {name}", text(&usual["result"]["value"]));
                self.send("Network.setUserAgentOverride", json!({ "userAgent": agent }), 30_000).await?;
                Some(agent)
            }
            None => None,
        };
        // A page without a gate has nothing to do with it, so it is as fast as ever.
        let gate = (o.gate.is_some() || o.sealed)
            .then(|| Porter::new(o.gate.clone(), o.sealed, light, agent, self.wire.clone(), text(&target["targetId"]).to_string()))
            .map(|porter| self.gate.get_or_init(|| porter));
        let (seen, porter, ours) = (Arc::clone(&self.seen), gate.cloned(), session.clone());
        self.wire.listen(session, move |method, p| {
            porter.as_ref().and_then(|porter| porter.hear(&ours, method, p)).or_else(|| lock(&seen).hear(method, p))
        });
        let send = |method: &'static str, params: Value| self.send(method, params, 30_000);
        tokio::try_join!(send("Page.enable", json!({})), send("Runtime.enable", json!({})), send("Network.enable", json!({})))?;
        if light && o.sealed {
            // Scripts in frames that a page writes itself would run before ours.
            let load = json!({ "externalStylesheets": true, "subFrame": false, "worker": false, "beacon": false, "images": false, "media": false });
            send("LP.configureLoading", load).await?;
        } else if light {
            let _ = send("LP.configureLoading", json!({ "externalStylesheets": true })).await;
        }
        send("Emulation.setDeviceMetricsOverride", json!({ "width": 1280, "height": 800, "deviceScaleFactor": 1, "mobile": false }))
            .await?;
        if !light {
            // The same page on every computer, no matter whether its owner likes dark windows.
            send("Emulation.setEmulatedMedia", json!({ "features": [{ "name": "prefers-color-scheme", "value": "light" }] })).await?;
        }
        // The sign-in comes first: a sealed page writes only for itself.
        if let Some(state) = o.state {
            self.load_state(&state).await?;
        }
        if let Some(gate) = gate {
            gate.stand(session, "page", false).await?;
        }
        let ours = light.then_some(GAPS).into_iter().map(str::to_string);
        for source in ours.chain(o.before).chain([READER.to_string()]).chain(o.after) {
            send("Page.addScriptToEvaluateOnNewDocument", json!({ "source": source })).await?;
        }
        Ok(())
    }

    /// Why nothing may be done with the page right now
    fn stopped(&self) -> Option<Error> {
        let stop = lock(&self.stop);
        stop.0.is_cancelled().then(|| Error::new(stop.1.clone()))
    }

    async fn send(&self, method: &str, params: Value, limit: u64) -> Result<Value> {
        match self.stopped() {
            Some(why) => Err(why),
            None => self.wire.send(method, params, self.session.get().map(String::as_str), limit).await,
        }
    }

    async fn load_state(&self, state: &Value) -> Result<()> {
        if state["cookies"].as_array().is_some_and(|all| !all.is_empty()) {
            self.send("Network.setCookies", json!({ "cookies": state["cookies"] }), 30_000).await?;
        }
        if state["storage"].as_object().is_some_and(|all| !all.is_empty()) {
            let source = format!(
                "(() => {{ const s = {}[location.origin]; try {{ if (s && !sessionStorage.__pn) {{ sessionStorage.__pn = 1; for (const k in s) localStorage.setItem(k, s[k]); }} }} catch {{}} }})()",
                state["storage"]
            );
            self.send("Page.addScriptToEvaluateOnNewDocument", json!({ "source": source }), 30_000).await?;
        }
        Ok(())
    }

    async fn close(&self) {
        if !self.over.swap(true, Ordering::Relaxed) {
            // It goes on also if nobody waits for it any more.
            let _ = tokio::spawn(self.end()).await;
        }
    }

    /// All that has to happen at the end of the page. It needs no page any more.
    fn end(&self) -> impl Future<Output = ()> + Send + 'static {
        let (wire, gate, session) = (self.wire.clone(), self.gate.get().cloned(), self.session.get().cloned());
        let (context, left) = (json!({ "browserContextId": self.context.get() }), self.left());
        async move {
            if let (Some(gate), Some(session)) = (gate, session) {
                gate.shut(&session).await;
            }
            let _ = wire.send("Target.disposeBrowserContext", context, None, 2000).await;
            drop(left);
        }
    }

    /// What is still held when the page has ended
    fn left(&self) -> Left {
        Left {
            browser: self.browser.clone(),
            no: self.no,
            wire: self.wire.clone(),
            gate: self.gate.get().cloned(),
            _place: lock(&self.place).take(),
        }
    }
}

impl Drop for Tab {
    fn drop(&mut self) {
        if self.over.swap(true, Ordering::Relaxed) {
            return;
        }
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) if self.gate.get().is_some() && !self.wire.closed() => drop(runtime.spawn(self.end())),
            _ => {
                self.wire.post("Target.disposeBrowserContext", json!({ "browserContextId": self.context.get() }), None);
                drop(self.left());
            }
        }
    }
}

/// The connection of a page and its place. Letting go of this closes the connection, and the next one in line gets the place.
struct Left {
    browser: Browser,
    no: u64,
    wire: Wire,
    gate: Option<Arc<Porter>>,
    _place: Option<OwnedSemaphorePermit>,
}

impl Drop for Left {
    fn drop(&mut self) {
        if let Some(gate) = &self.gate {
            gate.leave();
        }
        self.wire.close();
        lock(&self.browser.0.open).remove(&self.no);
    }
}

/// Keys that have a name: the name, its code, its number, and what it types
const KEYS: [(&str, &str, u32, &str); 14] = [
    ("Enter", "Enter", 13, "\r"),
    ("Tab", "Tab", 9, ""),
    ("Escape", "Escape", 27, ""),
    ("Backspace", "Backspace", 8, ""),
    ("Delete", "Delete", 46, ""),
    ("ArrowUp", "ArrowUp", 38, ""),
    ("ArrowDown", "ArrowDown", 40, ""),
    ("ArrowLeft", "ArrowLeft", 37, ""),
    ("ArrowRight", "ArrowRight", 39, ""),
    ("Home", "Home", 36, ""),
    ("End", "End", 35, ""),
    ("PageUp", "PageUp", 33, ""),
    ("PageDown", "PageDown", 34, ""),
    (" ", "Space", 32, " "),
];

fn modifier(name: &str) -> u32 {
    match name.to_lowercase().as_str() {
        "alt" => 1,
        "control" | "ctrl" => 2,
        "meta" | "cmd" => 4,
        "shift" => 8,
        _ => 0,
    }
}

/// A chord such as "Control+A" as the browser wants it, and the text that it types
fn key(chord: &str) -> (Value, String) {
    let mut parts: Vec<_> = chord.split('+').filter(|p| !p.is_empty()).collect();
    let last = parts.pop().unwrap_or("+");
    let modifiers = parts.iter().fold(0, |all, p| all | modifier(p));
    let low = last.to_lowercase();
    let low = match low.as_str() {
        "esc" => "escape",
        "return" => "enter",
        "del" => "delete",
        " " => "space",
        other => other,
    };
    let named = KEYS.iter().find(|(_, code, ..)| code.eq_ignore_ascii_case(low) || code.to_lowercase() == format!("arrow{low}"));
    if let Some((key, code, number, types)) = named {
        return (json!({ "key": key, "code": code, "windowsVirtualKeyCode": number, "modifiers": modifiers }), types.to_string());
    }
    let up = last.to_uppercase();
    let letter = last.len() == 1 && last.as_bytes()[0].is_ascii_alphabetic();
    let code = if letter { format!("Key{up}") } else { last.to_string() };
    let number = up.encode_utf16().next().unwrap_or_default();
    let types = if modifiers & !8 == 0 { last } else { "" };
    (json!({ "key": last, "code": code, "windowsVirtualKeyCode": number, "modifiers": modifiers }), types.to_string())
}

/// Which button of the mouse, and how often it is pressed
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Press {
    pub double: bool,
    pub right: bool,
}

impl Page {
    pub fn browser(&self) -> &Browser {
        &self.0.browser
    }

    /// Is it closed, or did the browser let go of it?
    pub fn closed(&self) -> bool {
        self.0.over.load(Ordering::Relaxed) || self.0.wire.closed()
    }

    /// Was it opened with `plain`?
    pub fn plain(&self) -> bool {
        self.0.plain
    }

    /// Was it opened with `sealed`?
    pub fn sealed(&self) -> bool {
        self.0.sealed
    }

    fn seen(&self) -> MutexGuard<'_, Seen> {
        lock(&self.0.seen)
    }

    /// The HTTP status of the page
    pub fn status(&self) -> Option<u16> {
        self.seen().status
    }

    /// What the website said about the document, such as `retry-after`
    pub fn header(&self, name: &str) -> Option<String> {
        self.seen().header(name).map(str::to_string)
    }

    /// The last requests of its scripts, 200 at most
    pub fn requests(&self) -> Vec<Request> {
        self.seen().requests.iter().cloned().collect()
    }

    /// The last errors in its scripts, 50 at most
    pub fn errors(&self) -> Vec<String> {
        self.seen().errors.iter().cloned().collect()
    }

    /// All addresses the page has been on, in their order
    pub fn visited(&self) -> Vec<String> {
        self.seen().visited.clone()
    }

    /// Sends one DevTools command to the page.
    pub async fn send(&self, method: &str, params: Value) -> Result<Value> {
        self.0.send(method, params, 30_000).await
    }

    /// Ends everything that waits for this page, and nothing new can begin. `halt("")` lets it go on.
    pub fn halt(&self, why: &str) {
        let mut stop = lock(&self.0.stop);
        match (why.is_empty(), stop.0.is_cancelled()) {
            (true, true) => *stop = Default::default(),
            (false, false) => {
                stop.1 = why.to_string();
                stop.0.cancel();
                self.0.wire.drop_all(self.0.session.get().map(String::as_str), &Error::new(why));
            }
            _ => {}
        }
    }

    /// Does nothing for so many milliseconds, or until somebody says `halt`.
    pub async fn rest(&self, ms: u64) -> Result<()> {
        let stop = lock(&self.0.stop).0.clone();
        tokio::select! {
            biased;
            () = stop.cancelled() => Err(self.0.stopped().unwrap_or_else(gone)),
            () = sleep(Duration::from_millis(ms)) => Ok(()),
        }
    }

    /// Runs JavaScript inside the page and brings back plain data. No value is `Value::Null`.
    pub async fn eval(&self, js: &str) -> Result<Value> {
        let mut r = self.send("Runtime.evaluate", json!({ "expression": js, "returnByValue": true, "awaitPromise": true })).await?;
        let wrong = &r["exceptionDetails"];
        if !wrong.is_null() {
            let said = [&wrong["exception"]["description"], &wrong["text"]].map(text);
            return Err(Error::new(said.into_iter().find(|t| !t.is_empty()).unwrap_or("error")));
        }
        Ok(r["result"]["value"].take())
    }

    /// Runs a JavaScript function, such as `(a, b) => a + b`, inside the page. `args` is a list: `json!([1, 2])`.
    pub async fn eval_with(&self, function: &str, args: Value) -> Result<Value> {
        self.eval(&format!("({function})({})", arguments(&args))).await
    }

    /// Calls one of our own helpers inside the page (`window.__pacenote` in js/inpage.js). `args` is a list: `json!([12])`.
    pub async fn call(&self, name: &str, args: Value) -> Result<Value> {
        Ok(self.ask(name, args).await?.unwrap_or(Value::Null))
    }

    /// The same, but it brings back what you need. JSON text both ways: faster than letting the browser describe a big object.
    pub(crate) async fn ask<T: DeserializeOwned>(&self, name: &str, args: Value) -> Result<Option<T>> {
        let r = self.eval(&format!("JSON.stringify(window.__pacenote?.{name}({}) ?? null)", arguments(&args))).await?;
        match r.as_str() {
            Some(json) => Ok(serde_json::from_str(&js::mend(json))?),
            None => Ok(None),
        }
    }

    pub async fn goto(&self, url: &str) -> Result<Where> {
        self.goto_within(url, 20_000).await
    }

    /// The same with a limit of your own, in milliseconds
    pub async fn goto_within(&self, url: &str, timeout: u64) -> Result<Where> {
        let to = whole(url);
        let turned = || self.0.gate.get().and_then(|gate| gate.turned());
        turned();
        let (was, doc) = {
            let mut seen = self.seen();
            seen.mime.clear();
            (seen.status.take(), seen.docs)
        };
        let r = self.0.send("Page.navigate", json!({ "url": to }), timeout + 5000).await?;
        let wrong = text(&r["errorText"]);
        if !wrong.is_empty() {
            let file = r["isDownload"].as_bool().unwrap_or_default().then_some("is a file to download, not a web page");
            return Err(Error::new(match turned().or(file) {
                Some(why) => format!("{to} {why}"),
                None => format!("could not open {to}: {wrong}"),
            }));
        }
        // If only the part behind the # is new, the page stays and nothing is loaded.
        let load = !text(&r["loaderId"]).is_empty();
        if !load {
            let mut seen = self.seen();
            seen.status = seen.status.or(was);
        }
        self.calm(Settle { timeout, load, ..Default::default() }, doc).await?;
        self.here().await
    }

    /// Where are we, and did the site turn us away?
    pub async fn here(&self) -> Result<Where> {
        let at = self.eval("[location.href, document.title]").await.unwrap_or_default();
        let (url, title) = (text(&at[0]).to_string(), js::tame(text(&at[1])));
        let mut wall = String::new();
        if self.browser().kind() == Engine::Lightpanda
            && let Ok(s) = self.send("LP.getPageStatus", json!({})).await
        {
            let status = s["httpStatus"].as_f64().map(|n| n as u16).filter(|n| *n != 0);
            let mut seen = self.seen();
            seen.status = status.or(seen.status);
            wall = text(&s["botChallenge"]).to_string();
        }
        Ok(Where { url, title, status: self.status(), wall })
    }

    /// One page back is `-1`, one forward `1`.
    pub async fn history(&self, step: i32) -> Result<()> {
        let h = self.send("Page.getNavigationHistory", json!({})).await.unwrap_or_default();
        let doc = self.seen().docs;
        let at = h["currentIndex"].as_i64().and_then(|now| usize::try_from(now + i64::from(step)).ok());
        match at.and_then(|at| h["entries"].get(at)) {
            Some(to) => self.send("Page.navigateToHistoryEntry", json!({ "entryId": to["id"] })).await?,
            None => self.eval(&format!("history.go({step})")).await?,
        };
        self.calm(Settle { load: true, ..Default::default() }, doc).await?;
        Ok(())
    }

    /// Waits until the page is calm: loaded, no requests running, nothing changing. Says whether it became calm.
    /// Gives up after `timeout`, because some pages never stop moving.
    pub async fn settle(&self, o: Settle) -> Result<bool> {
        let doc = self.seen().docs;
        self.calm(o, doc).await
    }

    /// `doc`: how many documents there were before a new one was asked for
    async fn calm(&self, o: Settle, doc: u64) -> Result<bool> {
        let end = Instant::now() + Duration::from_millis(o.timeout);
        let coming = || {
            let seen = self.seen();
            seen.docs == doc && seen.status.is_none()
        };
        if o.load {
            while coming() && Instant::now() < end && !self.0.wire.closed() {
                self.rest(15).await?;
            }
        } else {
            self.rest(30).await?;
        }
        while Instant::now() < end {
            let c: Option<Calm> = self.ask("calm", json!([])).await.unwrap_or_default();
            if self.0.wire.closed() {
                return Err(gone());
            }
            if c.as_ref().is_some_and(|c| self.is_calm(c, o.idle)) {
                return Ok(true);
            }
            self.rest(c.map_or(60, |c| c.wait(o.idle))).await?;
        }
        Ok(false)
    }

    fn is_calm(&self, c: &Calm, idle: u64) -> bool {
        let seen = self.seen();
        let quiet = seen.quiet_for();
        let loaded = c.ready == "complete" || (c.ready == "interactive" && quiet > 1500);
        c.due == 0.0 && c.idle >= idle as f64 && loaded && if seen.busy.is_empty() { quiet >= 60 } else { quiet > 2500 }
    }

    /// The page as a tree of numbered controls, headings and texts. If the page was opened with `plain`,
    /// it is read as an ordinary AI agent sees it, and `lines` is the page in the form of Playwright's snapshots.
    pub async fn index(&self) -> Result<Snap> {
        self.index_as(self.plain()).await
    }

    /// The same, but you say how to read it.
    pub async fn index_as(&self, plain: bool) -> Result<Snap> {
        let mut tries = 1;
        let mut snap = loop {
            match self.read(plain).await {
                Ok(snap) => break snap,
                Err(e) if tries == 4 => return Err(e),
                Err(_) => self.settle(Settle { timeout: 2000, ..Default::default() }).await?,
            };
            tries += 1;
        };
        if let Some(last) = self.ask::<[u64; 2]>("last", json!([])).await? {
            let mut seen = self.seen();
            seen.next = [seen.next[0].max(last[0]), seen.next[1].max(last[1])];
        }
        let mime = self.seen().mime.clone();
        // An empty page says nothing, and an AI would try it again and again.
        if !plain && snap.nodes.is_empty() && !mime.is_empty() && !shown(&mime) {
            let t = format!("This is a file ({mime}), not a web page. What is in it cannot be read here.");
            snap.nodes.push(Node { k: Kind::Text, t, p: -1, ..Default::default() });
        }
        Ok(snap)
    }

    /// What Playwright calls the elements with these numbers: the role, the name, and the frames they are in (as it finds them).
    /// The role is empty if it does not know one.
    pub async fn called(&self, numbers: &[u32]) -> Result<Vec<(String, String, Vec<String>)>> {
        self.get_ready(true).await?;
        let light = self.browser().kind() == Engine::Lightpanda;
        Ok(self.ask("called", json!([numbers, light])).await?.unwrap_or_default())
    }

    /// Brings our reader into the page, if it is not there yet.
    async fn get_ready(&self, plain: bool) -> Result<()> {
        let more = if plain { format!("; window.__pacenote.plain || {PLAIN}") } else { String::new() };
        self.eval(&format!("window.__pacenote || {READER}{more}")).await?;
        Ok(())
    }

    async fn read(&self, plain: bool) -> Result<Snap> {
        self.get_ready(plain).await?;
        let next = self.seen().next;
        self.call("startAt", json!(next)).await?;
        let light = self.browser().kind() == Engine::Lightpanda;
        let snap = if plain { self.ask("plain", json!([light])).await? } else { self.ask("index", json!([])).await? };
        snap.ok_or_else(|| Error::new("the page could not be read"))
    }

    // --------------------------------------------------------------- hands

    async fn mouse(&self, kind: &str, x: f64, y: f64, button: &str, count: u32) -> Result<()> {
        let mut e = json!({ "type": kind, "x": x, "y": y, "button": button, "clickCount": count });
        if kind == "mouseMoved" && button != "none" {
            e["buttons"] = 1.into();
        }
        self.send("Input.dispatchMouseEvent", e).await?;
        Ok(())
    }

    /// Moves the mouse there.
    pub async fn point_at(&self, x: f64, y: f64) -> Result<()> {
        self.mouse("mouseMoved", x, y, "none", 0).await
    }

    pub async fn click_at(&self, x: f64, y: f64) -> Result<()> {
        self.click_with(x, y, Press::default()).await
    }

    /// The same twice, or with the right button
    pub async fn click_with(&self, x: f64, y: f64, how: Press) -> Result<()> {
        let button = if how.right { "right" } else { "left" };
        self.point_at(x, y).await?;
        for n in 1..=if how.double { 2 } else { 1 } {
            self.mouse("mousePressed", x, y, button, n).await?;
            self.mouse("mouseReleased", x, y, button, n).await?;
        }
        Ok(())
    }

    /// Takes something at one point and lets go of it at another.
    pub async fn drag(&self, from: (f64, f64), to: (f64, f64)) -> Result<()> {
        self.point_at(from.0, from.1).await?;
        self.mouse("mousePressed", from.0, from.1, "left", 1).await?;
        for i in 1..=8 {
            let part = f64::from(i) / 8.0;
            self.mouse("mouseMoved", from.0 + (to.0 - from.0) * part, from.1 + (to.1 - from.1) * part, "left", 0).await?;
        }
        self.mouse("mouseReleased", to.0, to.1, "left", 1).await
    }

    /// Turns the wheel of the mouse: down is more than zero.
    pub async fn wheel(&self, x: f64, y: f64, down: f64) -> Result<()> {
        self.send("Input.dispatchMouseEvent", json!({ "type": "mouseWheel", "x": x, "y": y, "deltaX": 0, "deltaY": down })).await?;
        Ok(())
    }

    /// Types into whatever has the focus, all at once.
    pub async fn insert(&self, text: &str) -> Result<()> {
        self.send("Input.insertText", json!({ "text": text })).await?;
        Ok(())
    }

    /// Types letter by letter, for fields that listen to every key.
    pub async fn type_slow(&self, text: &str) -> Result<()> {
        for c in text.chars() {
            let c = c.to_string();
            self.send("Input.dispatchKeyEvent", json!({ "type": "keyDown", "key": c, "text": c })).await?;
            self.send("Input.dispatchKeyEvent", json!({ "type": "keyUp", "key": c })).await?;
        }
        Ok(())
    }

    /// Presses a key or a chord such as "Control+A".
    pub async fn press(&self, chord: &str) -> Result<()> {
        let (up, types) = key(chord);
        let mut down = up.clone();
        if !types.is_empty() {
            down["text"] = types.into();
        }
        for (kind, mut e) in [("keyDown", down), ("keyUp", up)] {
            e["type"] = kind.into();
            self.send("Input.dispatchKeyEvent", e).await?;
        }
        Ok(())
    }

    /// Puts files into the upload field with the number `i`.
    pub async fn set_files(&self, i: u32, files: &[String]) -> Result<()> {
        let field = format!(
            "(() => {{ const e = window.__pacenote.elementOf({i}); return e?.localName === 'label' && e.control ? e.control : e; }})()"
        );
        let r = self.send("Runtime.evaluate", json!({ "expression": field })).await?;
        self.send("DOM.setFileInputFiles", json!({ "files": files, "objectId": r["result"]["objectId"] })).await?;
        Ok(())
    }

    /// A PNG picture of what can be seen
    pub async fn screenshot(&self) -> Result<Vec<u8>> {
        let r = self.send("Page.captureScreenshot", json!({ "format": "png" })).await?;
        base64::engine::general_purpose::STANDARD.decode(text(&r["data"])).map_err(|e| Error::new(e.to_string()))
    }

    // --------------------------------------------------- staying signed in

    /// Cookies and local storage, so a sign-in can be used again: `{"cookies": [..], "storage": {"https://shop.com": {..}}}`.
    pub async fn save_state(&self) -> Result<Value> {
        let mut got = match self.send("Network.getAllCookies", json!({})).await {
            Ok(got) => got,
            Err(_) => self.0.wire.send("Storage.getCookies", json!({ "browserContextId": self.0.context.get() }), None, 30_000).await?,
        };
        let mut r = self.eval("[location.origin, (() => { try { return { ...localStorage } } catch { return {} } })()]").await?;
        let mut storage = json!({});
        if r[1].as_object().is_some_and(|all| !all.is_empty()) {
            storage[text(&r[0])] = r[1].take();
        }
        Ok(json!({ "cookies": got["cookies"].take(), "storage": storage }))
    }

    pub async fn load_state(&self, state: &Value) -> Result<()> {
        self.0.load_state(state).await
    }

    pub async fn close(&self) {
        self.0.close().await;
    }
}

/// What the page says about itself: milliseconds since the last change, how far it is, and milliseconds until something is planned to happen
#[derive(Default, Deserialize)]
#[serde(default)]
struct Calm {
    idle: f64,
    ready: String,
    due: f64,
}

impl Calm {
    /// How long to wait before looking again
    fn wait(&self, idle: u64) -> u64 {
        let next = if self.due == 0.0 { idle as f64 - self.idle } else { self.due };
        next.clamp(20.0, 120.0) as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_has_asked_for_another_one_is_waited_for() {
        let mut seen = Seen::new();
        let mut hear = |method: &str, p: Value| {
            seen.hear(method, &p);
            seen.busy.len()
        };
        let asks = |to: &str| json!({ "frameId": "main", "reason": "formSubmissionGet", "url": "/booked", "disposition": to });
        assert_eq!(hear("Page.frameRequestedNavigation", asks("newTab")), 0, "another page");
        assert_eq!(hear("Page.frameRequestedNavigation", asks("currentTab")), 1);
        let xhr = json!({ "requestId": "1", "frameId": "main", "type": "XHR", "request": { "method": "GET", "url": "/x" } });
        assert_eq!(hear("Network.requestWillBeSent", xhr), 2, "that is not what was asked for");
        assert_eq!(hear("Network.loadingFinished", json!({ "requestId": "1" })), 1);
        let begins = json!({ "requestId": "2", "frameId": "main", "type": "Document", "request": { "method": "GET", "url": "/booked" } });
        assert_eq!(hear("Network.requestWillBeSent", begins), 1, "it loads");
        assert_eq!(hear("Network.loadingFinished", json!({ "requestId": "2" })), 0);
        // What the browser refuses to load is not waited for, and neither is a frame that is gone.
        hear("Page.frameRequestedNavigation", asks("currentTab"));
        assert_eq!(hear("Page.frameStoppedLoading", json!({ "frameId": "main" })), 0);
        hear("Page.frameRequestedNavigation", json!({ "frameId": "ad", "disposition": "currentTab" }));
        assert_eq!(hear("Page.frameDetached", json!({ "frameId": "ad" })), 0);
        hear("Page.frameRequestedNavigation", json!({ "frameId": "ad", "disposition": "currentTab" }));
        assert_eq!(hear("Page.frameNavigated", json!({ "frame": { "id": "ad", "parentId": "main", "url": "about:blank" } })), 0);
    }
}
