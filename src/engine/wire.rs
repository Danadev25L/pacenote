//! The wire to the browser: one WebSocket that carries our questions, its answers and what happens in between.
//! Every page speaks in a session of its own, so one wire can also serve many pages.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{sleep, timeout};
use tokio_tungstenite::tungstenite::{Message, protocol::WebSocketConfig};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async_with_config};
use tokio_util::sync::CancellationToken;

use super::lock;
use crate::js;
use crate::types::{Error, Result};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
type Tell = oneshot::Sender<Result<Value>>;
/// Who waits for an answer, and in which session
type Waiting = HashMap<u64, (Option<String>, Tell)>;

/// What is said when the browser is no longer there
pub(super) fn gone() -> Error {
    Error::new("the browser closed the connection")
}

/// What to send at once after something has happened: a command and its parameters
pub(super) type Reply = Option<(&'static str, Value)>;

/// Hears what happens in one session: its name and what the browser says about it
type Ear = Arc<dyn Fn(&str, &Value) -> Reply + Send + Sync>;

#[derive(Deserialize)]
struct Incoming {
    #[serde(default)]
    id: u64,
    #[serde(default)]
    method: String,
    #[serde(default, rename = "sessionId")]
    session: Option<String>,
    #[serde(default)]
    params: Value,
    #[serde(default)]
    result: Value,
    error: Option<Value>,
}

/// One DevTools connection. A cheap handle: clones are the same connection.
#[derive(Clone)]
pub(super) struct Wire(Arc<Line>);

struct Line {
    out: mpsc::UnboundedSender<String>,
    last: AtomicU64,
    /// who waits for an answer; nothing at all once the connection is closed
    waiting: std::sync::Mutex<Option<Waiting>>,
    ears: std::sync::Mutex<HashMap<String, Ear>>,
    over: CancellationToken,
}

impl Wire {
    /// `tries`: Chrome turns some away when many knock at the same moment, so knock again.
    pub async fn open(url: &str, tries: u32) -> Result<Wire> {
        let mut n = 1;
        let socket = loop {
            // JavaScript has no limit for the size of a message, and a picture of a page can be big.
            let config = WebSocketConfig::default().max_message_size(None).max_frame_size(None);
            match connect_async_with_config(url, Some(config), true).await {
                Ok((socket, _)) => break socket,
                Err(_) if n >= tries => return Err(Error::new(format!("cannot reach the browser: {url}"))),
                Err(_) => sleep(Duration::from_millis(20 << n)).await,
            }
            n += 1;
        };
        let (out, inbox) = mpsc::unbounded_channel();
        let waiting = std::sync::Mutex::new(Some(Waiting::new()));
        let line = Arc::new(Line { out, last: AtomicU64::new(0), waiting, ears: Default::default(), over: CancellationToken::new() });
        tokio::spawn(run(socket, inbox, line.clone()));
        Ok(Wire(line))
    }

    /// From now on `ear` hears everything that happens in this session. What it returns is sent back at once.
    pub fn listen(&self, session: &str, ear: impl Fn(&str, &Value) -> Reply + Send + Sync + 'static) {
        lock(&self.0.ears).insert(session.to_string(), Arc::new(ear));
    }

    /// Nobody is interested in this session any more.
    pub fn forget(&self, session: &str) {
        lock(&self.0.ears).remove(session);
    }

    pub fn closed(&self) -> bool {
        lock(&self.0.waiting).is_none()
    }

    /// Everybody who still waits for an answer in this session hears that none will come.
    pub fn drop_all(&self, session: Option<&str>, why: &Error) {
        let ours = |of: &Option<String>| of.as_deref() == session;
        let all: Vec<_> =
            lock(&self.0.waiting).iter_mut().flat_map(|all| all.extract_if(|_, (of, _)| ours(of)).collect::<Vec<_>>()).collect();
        for (_, (_, tell)) in all {
            let _ = tell.send(Err(why.clone()));
        }
    }

    /// Asks the browser something and waits for the answer, `limit` milliseconds at most.
    pub async fn send(&self, method: &str, params: Value, session: Option<&str>, limit: u64) -> Result<Value> {
        let (tell, hear) = oneshot::channel();
        let id = self.0.last.fetch_add(1, Ordering::Relaxed) + 1;
        match lock(&self.0.waiting).as_mut() {
            Some(all) => all.insert(id, (session.map(str::to_string), tell)),
            None => return Err(gone()),
        };
        let _asked = Asked { line: &self.0, id };
        if self.0.out.send(question(id, method, params, session)).is_err() {
            return Err(gone());
        }
        match timeout(Duration::from_millis(limit), hear).await {
            Ok(answer) => answer.unwrap_or_else(|_| Err(gone())),
            Err(_) => Err(Error::new(format!("{method} took longer than {} s", limit as f64 / 1000.0))),
        }
    }

    /// Sends something without waiting for an answer.
    pub fn post(&self, method: &str, params: Value, session: Option<&str>) {
        self.0.post(method, params, session);
    }

    pub fn close(&self) {
        self.0.end();
    }
}

/// Somebody waits for an answer. Whoever stops waiting is taken off the list.
struct Asked<'a> {
    line: &'a Line,
    id: u64,
}

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        if let Some(all) = lock(&self.line.waiting).as_mut() {
            all.remove(&self.id);
        }
    }
}

fn question(id: u64, method: &str, params: Value, session: Option<&str>) -> String {
    let mut q = json!({ "id": id, "method": method, "params": if params.is_null() { json!({}) } else { params } });
    if let Some(s) = session {
        q["sessionId"] = s.into();
    }
    q.to_string()
}

impl Line {
    fn post(&self, method: &str, params: Value, session: Option<&str>) {
        let id = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = self.out.send(question(id, method, params, session));
    }

    fn end(&self) {
        let all = lock(&self.waiting).take();
        for (_, tell) in all.into_iter().flat_map(HashMap::into_values) {
            let _ = tell.send(Err(gone()));
        }
        // Whoever listens may hold on to this line, so let go of them.
        let ears = std::mem::take(&mut *lock(&self.ears));
        drop(ears);
        self.over.cancel();
    }

    /// One message from the browser: an answer goes to the one who asked, everything else to the one who listens to that session.
    fn hear(&self, text: &str) {
        let Ok(m) = serde_json::from_str::<Incoming>(&js::mend(text)) else { return };
        if m.id == 0 {
            let Some(session) = m.session else { return };
            let ear = lock(&self.ears).get(&session).cloned();
            if let Some((method, params)) = ear.and_then(|ear| ear(&m.method, &m.params)) {
                self.post(method, params, Some(&session));
            }
            return;
        }
        let tell = lock(&self.waiting).as_mut().and_then(|all| all.remove(&m.id));
        let answer = match m.error {
            Some(e) => Err(Error::new(e["message"].as_str().unwrap_or("the browser refused"))),
            None => Ok(m.result),
        };
        if let Some((_, tell)) = tell {
            let _ = tell.send(answer);
        }
    }
}

/// Keeps the connection going. Writing and reading do not wait for each other,
/// or else both sides could stand there with a full pipe.
async fn run(socket: Socket, mut inbox: mpsc::UnboundedReceiver<String>, line: Arc<Line>) {
    let (mut out, mut coming) = socket.split();
    let over = line.over.clone();
    let write = async move {
        loop {
            tokio::select! {
                biased;
                text = inbox.recv() => match text {
                    Some(text) => if out.send(Message::text(text)).await.is_err() { break },
                    None => break,
                },
                () = over.cancelled() => break,
            }
        }
        // Say goodbye, but do not wait long for somebody who may be gone already.
        let _ = timeout(Duration::from_millis(500), out.close()).await;
    };
    let writer = tokio::spawn(write);
    loop {
        let next = tokio::select! {
            next = coming.next() => next,
            () = line.over.cancelled() => break,
        };
        match next {
            Some(Ok(Message::Text(text))) => line.hear(&text),
            Some(Ok(Message::Close(_)) | Err(_)) | None => break,
            Some(Ok(_)) => {}
        }
    }
    line.end();
    let _ = writer.await;
}
