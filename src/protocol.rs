//! The part of the Model Context Protocol that a server with tools needs, over stdin and stdout.
//! It is small on purpose: every program that uses the server starts a copy of it.

use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use futures_util::stream::FuturesUnordered;
use futures_util::{FutureExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::js;
use crate::types::Result;

/// How long a person has time to answer a question
pub const PATIENCE: Duration = Duration::from_secs(600);

/// How long the first question waits for the browser to be downloaded. Many programs give up after a minute.
pub const FIRST: Duration = Duration::from_secs(40);
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// How a server introduces itself.
#[derive(Clone, Debug, Default)]
pub struct About {
    pub name: String,
    pub title: String,
    pub version: String,
    /// tells the AI on the other side what the tools are good for
    pub instructions: String,
}

/// What a tool returns. `bad` means that it did not work.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reply {
    pub text: String,
    pub bad: bool,
}

impl Reply {
    pub fn good(text: impl Into<String>) -> Self {
        Reply { text: text.into(), bad: false }
    }
    pub fn bad(text: impl Into<String>) -> Self {
        Reply { text: text.into(), bad: true }
    }
}

/// What a tool gets along with its arguments.
#[derive(Clone)]
pub struct Call {
    /// ends when the other program does not want the result any more
    pub signal: CancellationToken,
    /// tells the other program how far it is
    pub say: Arc<dyn Fn(&str) + Send + Sync>,
}

impl Default for Call {
    /// Somebody who waits for the end and wants to hear nothing before
    fn default() -> Self {
        Call { signal: CancellationToken::new(), say: Arc::new(|_| {}) }
    }
}

/// What a server offers. Yours lists its tools and says in `call` what they do.
pub trait Tools: Send + Sync {
    fn about(&self) -> About;
    /// Each with `name`, `title`, `description`, `inputSchema` and `annotations`.
    fn tools(&self) -> Vec<Value>;
    /// What a tool does.
    fn call<'a>(&'a self, name: &'a str, args: Value, o: Call) -> BoxFuture<'a, Result<Reply>>;
    /// The other program has hung up.
    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}

/// The program on the other side.
#[derive(Clone)]
pub struct Peer(Arc<Other>);

struct Other {
    send: Box<dyn Fn(Value) + Send + Sync>,
    can_ask: AtomicBool,
    waiting: Mutex<HashMap<String, oneshot::Sender<Value>>>,
    id: AtomicU64,
}

impl Peer {
    pub fn new(send: impl Fn(Value) + Send + Sync + 'static) -> Self {
        Peer(Arc::new(Other { send: Box::new(send), can_ask: AtomicBool::new(false), waiting: Mutex::default(), id: AtomicU64::new(0) }))
    }

    pub fn send(&self, message: Value) {
        (self.0.send)(message);
    }

    /// Can the other program show a question to its person?
    pub fn can_ask(&self) -> bool {
        self.0.can_ask.load(Ordering::Relaxed)
    }

    /// Shows a question to the person in front of the other program. Returns `{action, content}`.
    /// There is no answer if nobody gives one within `limit`, or if `signal` says stop.
    pub async fn ask(&self, message: &str, schema: Value, signal: &CancellationToken, limit: Duration) -> Option<Value> {
        if signal.is_cancelled() {
            return None;
        }
        let id = format!("ask-{}", self.0.id.fetch_add(1, Ordering::Relaxed) + 1);
        let (tell, reply) = oneshot::channel();
        self.waiting().insert(id.clone(), tell);
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": "elicitation/create", "params": { "message": message, "requestedSchema": schema } }));
        let _shown = Shown { peer: self, id };
        tokio::select! {
            m = reply => m.ok()?.get_mut("result").map(Value::take),
            () = signal.cancelled() => None,
            () = tokio::time::sleep(limit) => None,
        }
    }

    fn waiting(&self) -> std::sync::MutexGuard<'_, HashMap<String, oneshot::Sender<Value>>> {
        self.0.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A question in front of a person. When nobody waits for the answer any more, the other program may take it away again.
struct Shown<'a> {
    peer: &'a Peer,
    id: String,
}

impl Drop for Shown<'_> {
    fn drop(&mut self) {
        if self.peer.waiting().remove(&self.id).is_some() {
            let params = json!({ "requestId": self.id, "reason": "no answer in time" });
            self.peer.send(json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": params }));
        }
    }
}

/// An error of the protocol itself, with its number.
struct Wrong(i64, String);

/// Answers the messages of the other side.
pub struct Protocol {
    peer: Peer,
    tools: Arc<dyn Tools>,
    running: Mutex<HashMap<String, CancellationToken>>,
}

impl Protocol {
    pub fn new(peer: Peer, tools: Arc<dyn Tools>) -> Self {
        Protocol { peer, tools, running: Mutex::default() }
    }

    fn running(&self) -> std::sync::MutexGuard<'_, HashMap<String, CancellationToken>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// One message from the other side.
    pub async fn receive(&self, m: Value) {
        let method = m["method"].as_str().unwrap_or("");
        let Some(id) = m.get("id") else {
            if method == "notifications/cancelled"
                && let Some(stop) = self.running().get(&m["params"]["requestId"].to_string())
            {
                stop.cancel();
            }
            return;
        };
        if method.is_empty() {
            let waits = id.as_str().and_then(|id| self.peer.waiting().remove(id));
            if let Some(tell) = waits {
                let _ = tell.send(m);
            }
            return;
        }
        let stop = CancellationToken::new();
        self.running().insert(id.to_string(), stop.clone());
        let reply = match self.answer(method, &m["params"], &stop).await {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(Wrong(code, message)) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }),
        };
        self.running().remove(&id.to_string());
        if !stop.is_cancelled() {
            self.peer.send(reply);
        }
    }

    async fn answer(&self, method: &str, params: &Value, stop: &CancellationToken) -> Result<Value, Wrong> {
        match method {
            "initialize" => {
                let about = self.tools.about();
                let asks = params["capabilities"].get("elicitation").is_some_and(|e| !e.is_null());
                self.peer.0.can_ask.store(asks, Ordering::Relaxed);
                let version = VERSIONS.into_iter().find(|v| params["protocolVersion"] == *v).unwrap_or(VERSIONS[0]);
                Ok(json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": about.name, "title": about.title, "version": about.version },
                    "instructions": about.instructions,
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": self.tools.tools() })),
            "tools/call" => self.call(params, stop).await,
            _ => Err(Wrong(-32601, format!("unknown method: {method}"))),
        }
    }

    /// An error of a tool is an answer too: the AI on the other side reads it and can do better.
    async fn call(&self, params: &Value, stop: &CancellationToken) -> Result<Value, Wrong> {
        let name = params["name"].as_str().unwrap_or("");
        let tools = self.tools.tools();
        let Some(tool) = tools.iter().find(|t| t["name"] == name) else { return Err(Wrong(-32602, format!("unknown tool: {name}"))) };
        let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
        let missing = missing(&tool["inputSchema"], &args);
        let r = if missing.is_empty() {
            let o = Call { signal: stop.clone(), say: self.progress(&params["_meta"]["progressToken"]) };
            // A mistake of ours in one call must not end the server: the other program does not start it again.
            match AssertUnwindSafe(self.tools.call(name, args, o)).catch_unwind().await {
                Ok(r) => r.unwrap_or_else(|e| Reply::bad(format!("That did not work: {e}"))),
                Err(_) => Reply::bad("That did not work because of a mistake in this program. Other calls still work.".to_string()),
            }
        } else {
            Reply::bad(format!("Something is missing: {}", missing.join(", ")))
        };
        let mut result = json!({ "content": [{ "type": "text", "text": r.text }] });
        if r.bad {
            result["isError"] = json!(true);
        }
        Ok(result)
    }

    fn progress(&self, token: &Value) -> Arc<dyn Fn(&str) + Send + Sync> {
        let (peer, token, n) = (self.peer.clone(), token.clone(), AtomicU64::new(0));
        Arc::new(move |message| {
            if !token.is_null() {
                let progress = n.fetch_add(1, Ordering::Relaxed) + 1;
                let params = json!({ "progressToken": token, "progress": progress, "message": message });
                peer.send(json!({ "jsonrpc": "2.0", "method": "notifications/progress", "params": params }));
            }
        })
    }
}

/// The arguments that a tool needs and did not get, each with what it is for.
fn missing(schema: &Value, args: &Value) -> Vec<String> {
    let needed = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str);
    let gone = needed.filter(|k| args[*k].is_null());
    gone.map(|k| format!("`{k}` ({})", schema["properties"][k]["description"].as_str().unwrap_or(""))).collect()
}

/// Connects a server with the program that has started us, until that one hangs up.
pub async fn talk(
    make: impl FnOnce(Peer) -> Arc<dyn Tools>,
    input: impl AsyncRead + Unpin,
    mut output: impl AsyncWrite + Unpin + Send + 'static,
) {
    let (send, mut lines) = mpsc::unbounded_channel::<String>();
    // If nobody listens any more, `input` ends too.
    let writer = tokio::spawn(async move {
        while let Some(line) = lines.recv().await {
            if output.write_all(line.as_bytes()).await.is_err() || output.flush().await.is_err() {
                break;
            }
        }
    });
    let peer = Peer::new(move |m| {
        let _ = send.send(format!("{m}\n"));
    });
    let tools = make(peer.clone());
    let server = Protocol::new(peer.clone(), tools.clone());
    let no = |code: i64, message: &str| peer.send(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": code, "message": message } }));
    let mut input = BufReader::new(input);
    // All in one task and in the order in which they came: two calls for the same page must not overtake each other.
    let mut open = FuturesUnordered::new();
    let mut line = Vec::new();
    loop {
        tokio::select! {
            read = input.read_until(b'\n', &mut line) => {
                if !matches!(read, Ok(n) if n > 0 || !line.is_empty()) {
                    break;
                }
                let text = String::from_utf8_lossy(&line).into_owned();
                line.clear();
                if js::trim(&text).is_empty() {
                    continue;
                }
                match serde_json::from_str::<Value>(&js::mend(&text)) {
                    Err(_) => no(-32700, "not JSON"),
                    Ok(m) if m.is_object() => open.push(server.receive(m)),
                    Ok(_) => no(-32600, "not a message"),
                }
            }
            Some(()) = open.next(), if !open.is_empty() => {}
        }
    }
    let _ = tokio::time::timeout(Duration::from_secs(3), async { while open.next().await.is_some() {} }).await;
    // What is still running may hold on to the browser, so it has to go first.
    drop(open);
    tools.close().await;
    drop(server);
    drop(tools);
    drop(peer);
    let _ = tokio::time::timeout(Duration::from_secs(1), writer).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server with one tool, which breaks when it is told to
    struct Fragile;

    impl Tools for Fragile {
        fn about(&self) -> About {
            About::default()
        }

        fn tools(&self) -> Vec<Value> {
            vec![json!({ "name": "touch", "inputSchema": {} })]
        }

        fn call<'a>(&'a self, _: &'a str, args: Value, _: Call) -> BoxFuture<'a, Result<Reply>> {
            Box::pin(async move {
                assert!(args["hard"].is_null(), "broken on purpose");
                Ok(Reply::good("fine"))
            })
        }

        fn close(&self) -> BoxFuture<'_, ()> {
            Box::pin(async {})
        }
    }

    #[tokio::test]
    async fn a_call_that_breaks_does_not_end_the_server() {
        let (tell, mut heard) = mpsc::unbounded_channel();
        let protocol = Protocol::new(Peer::new(move |m| drop(tell.send(m))), Arc::new(Fragile));
        for (args, text) in [(json!({ "hard": true }), "a mistake in this program"), (json!({}), "fine")] {
            protocol
                .receive(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "touch", "arguments": args } }))
                .await;
            let answer = heard.recv().await.expect("an answer");
            assert!(answer["result"]["content"][0]["text"].as_str().is_some_and(|t| t.contains(text)), "{answer}");
        }
    }
}
