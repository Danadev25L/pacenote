//! Starting a browser, and making sure that it never outlives us.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, Command};
use tokio::sync::watch;
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;

use super::find::so_far;
use super::wire::Wire;
use super::{Engine, Launch, Say, find_chrome, find_lightpanda, install_lightpanda, lock};
use crate::js;
use crate::types::{Error, Result};

/// A browser that was just started: its address, and who looks after it
pub(super) struct Started {
    pub kind: Engine,
    pub url: String,
    pub keeper: Keeper,
    pub places: Option<usize>,
}

/// Starts the browser that was asked for. If none was, and Lightpanda does not start here, Chrome does the work.
pub(super) async fn start(o: Launch) -> Result<Started> {
    let named = match o.browser {
        Some(kind) => Some(kind),
        None => std::env::var("PACENOTE_ENGINE").ok().filter(|k| !k.is_empty()).map(|k| k.parse()).transpose()?,
    };
    if named == Some(Engine::Chrome) {
        return chrome(o).await;
    }
    if named.is_some() || o.path.is_some() || !o.install || find_chrome().is_none() {
        return lightpanda(o).await;
    }
    // There is no Lightpanda for Windows. Chrome is the normal way there and needs no word.
    if cfg!(windows) && find_lightpanda().is_none() {
        return chrome(o).await;
    }
    match lightpanda(o.clone()).await {
        Err(e) => {
            if let Some(say) = &o.say {
                let why = js::trim(&e.text);
                let end = if why.ends_with(['.', '!', '?']) { "" } else { "." };
                say(&format!("{why}{end} Chrome is used instead."));
            }
            chrome(o).await
        }
        started => started,
    }
}

/// Our browsers write what goes wrong to their error output, and nothing else is of interest.
fn quiet(program: &Path) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).kill_on_drop(true);
    c
}

fn free_port() -> Result<u16> {
    Ok(std::net::TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port())
}

/// Gets Lightpanda. Whoever cannot wait for it is told how far it is.
async fn fetched(say: Option<Say>, patience: Option<Duration>) -> Result<PathBuf> {
    let Some(long) = patience else { return install_lightpanda(say).await };
    match timeout(long, tokio::spawn(install_lightpanda(say))).await {
        Ok(done) => done.map_err(|e| Error::new(e.to_string()))?,
        Err(_) => Err(Error::new(format!(
            "The browser is still being downloaded: {}. It goes on by itself, so the next try may already work.",
            so_far()
        ))),
    }
}

async fn lightpanda(o: Launch) -> Result<Started> {
    let path = match o.path.or_else(find_lightpanda) {
        Some(path) => path,
        None if !o.install => return Err(Error::new("Lightpanda is not installed. Run: pacenote install")),
        None => fetched(o.say, o.patience).await?,
    };
    let (port, places) = (free_port()?, o.pages.unwrap_or(64));
    let child = quiet(&path)
        .args(["serve", "--host", "127.0.0.1", "--port", &port.to_string(), "--log-level", "fatal", "--disable-metrics"])
        .args(["--cdp-max-connections", &places.to_string(), "--load-resources", "stylesheet", "--load-resources", "iframe"])
        .args(o.args)
        .env("LIGHTPANDA_DISABLE_TELEMETRY", "true")
        .spawn()
        .map_err(|e| Error::new(format!("Lightpanda did not start. {e}")))?;
    let keeper = Keeper::new(child, None);
    let url = format!("ws://127.0.0.1:{port}/");
    let mut tries = 0;
    loop {
        match Wire::open(&url, 1).await {
            Ok(wire) => break wire.close(),
            Err(e) if tries > 100 || keeper.gone() => {
                keeper.stop().await;
                let log = keeper.log(400);
                return Err(Error::new(format!("Lightpanda did not start. {}", if log.is_empty() { e.text } else { log })));
            }
            Err(_) => sleep(Duration::from_millis(30)).await,
        }
        tries += 1;
    }
    Ok(Started { kind: Engine::Lightpanda, url, keeper, places: Some(places) })
}

/// A folder of its own for one Chrome, which nobody else may look into
fn own_folder() -> Result<PathBuf> {
    use std::hash::{BuildHasher, RandomState};
    let name = format!("pacenote-chrome-{:016x}", RandomState::new().hash_one(std::process::id()));
    let folder = std::env::temp_dir().join(name);
    #[cfg_attr(windows, allow(unused_mut))]
    let mut make = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
    make.create(&folder)?;
    Ok(folder)
}

async fn chrome(o: Launch) -> Result<Started> {
    let path = o.path.or_else(find_chrome).ok_or_else(|| Error::new("Chrome was not found. Set CHROME_PATH, or use Lightpanda."))?;
    let folder = own_folder()?;
    let child = quiet(&path)
        .args((!o.show).then_some("--headless=new"))
        .args(["--remote-debugging-port=0", &format!("--user-data-dir={}", folder.display())])
        .args(["--no-first-run", "--no-default-browser-check", "--disable-background-networking"])
        // Without these three, Chrome puts a page to sleep as soon as the window of another page lies over it. Then every move of the mouse takes 5 seconds.
        .args(["--disable-backgrounding-occluded-windows", "--disable-renderer-backgrounding", "--disable-background-timer-throttling"])
        .args(["--disable-sync", "--mute-audio", "--window-size=1280,800"])
        // It would send reports about a page to the website by itself, also after the page is closed.
        .arg("--disable-features=Reporting,DocumentReporting,NetworkErrorLogging")
        // Without this, `<link rel=prerender>` lets Chrome load an address in a hidden page of its own, which never comes to a gate.
        .arg("--enable-features=NoStatePrefetchHoldback")
        .args(o.args)
        .arg("about:blank")
        .spawn()
        .map_err(|e| Error::new(format!("Chrome did not start. {e}")))?;
    let keeper = Keeper::new(child, Some(folder));
    for _ in 0..300 {
        if let Some(url) = address(&keeper.log(4000)) {
            return Ok(Started { kind: Engine::Chrome, url, keeper, places: o.pages });
        }
        if keeper.gone() {
            break;
        }
        sleep(Duration::from_millis(50)).await;
    }
    keeper.stop().await;
    Err(Error::new(format!("Chrome did not start. {}", keeper.log(300))))
}

/// Chrome chooses its address itself and says it when it is ready.
fn address(log: &str) -> Option<String> {
    let rest = log.split("DevTools listening on ").nth(1)?;
    // Without the end of the line it may not be the whole address yet.
    let end = rest.find(char::is_whitespace)?;
    Some(rest[..end].to_string()).filter(|url| url.starts_with("ws:"))
}

#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Life {
    Running,
    Ended,
    /// ended, and nothing of it is left on the computer
    Clean,
}

/// Looks after a browser that we started. `stop` ends it, and so does dropping the keeper.
pub(super) struct Keeper {
    pub pid: Option<u32>,
    end: CancellationToken,
    life: watch::Receiver<Life>,
    log: Arc<Mutex<String>>,
}

impl Keeper {
    /// `folder`: the folder made for it, which goes with it
    fn new(mut child: Child, folder: Option<PathBuf>) -> Keeper {
        let (tell, life) = watch::channel(Life::Running);
        let (end, log) = (CancellationToken::new(), Arc::default());
        if let Some(errors) = child.stderr.take() {
            tokio::spawn(listen(errors, Arc::clone(&log), end.clone()));
        }
        let pid = child.id();
        tokio::spawn(keep(child, folder, end.clone(), tell));
        Keeper { pid, end, life, log }
    }

    /// Has it ended?
    pub fn gone(&self) -> bool {
        *self.life.borrow() != Life::Running
    }

    /// The last `n` signs of what it wrote to its error output
    pub fn log(&self, n: usize) -> String {
        let log = lock(&self.log);
        js::slice(&log, js::len(&log).saturating_sub(n), usize::MAX).to_string()
    }

    pub async fn stop(&self) {
        self.end.cancel();
        // An error means that the one who tells is gone, and the browser with it.
        let _ = self.life.clone().wait_for(|life| *life == Life::Clean).await;
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        self.end.cancel();
    }
}

/// Collects the error output, the last 4000 signs of it. A stuck helper of the browser can hold on to it for long, so it ends with `end`.
async fn listen(mut errors: impl AsyncRead + Unpin, log: Arc<Mutex<String>>, end: CancellationToken) {
    let mut piece = [0; 4096];
    loop {
        let n = tokio::select! {
            n = errors.read(&mut piece) => n.unwrap_or(0),
            () = end.cancelled() => return,
        };
        if n == 0 {
            return;
        }
        let mut log = lock(&log);
        log.push_str(&String::from_utf8_lossy(&piece[..n]));
        let from = js::len(&log).saturating_sub(4000);
        *log = js::slice(&log, from, usize::MAX).to_string();
    }
}

/// Waits until the browser ends by itself or shall end, and cleans up after it.
async fn keep(mut child: Child, folder: Option<PathBuf>, end: CancellationToken, tell: watch::Sender<Life>) {
    let watcher = watch_over(&child, folder.as_deref());
    tokio::select! {
        _ = child.wait() => {}
        () = end.cancelled() => stop(&mut child).await,
    }
    // From now on its number may belong to somebody else.
    if let Some(mut watcher) = watcher {
        let _ = watcher.kill().await;
    }
    tell.send_replace(Life::Ended);
    if let Some(folder) = folder {
        clean(&folder).await;
    }
    tell.send_replace(Life::Clean);
}

/// First politely. If that does not help within a moment, not politely.
async fn stop(child: &mut Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        let _ = Command::new("/bin/sh")
            .args(["-c", "kill -TERM \"$0\"", &pid.to_string()])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
        if tokio::time::timeout(Duration::from_millis(1500), child.wait()).await.is_ok() {
            return;
        }
    }
    let _ = child.kill().await;
}

/// Now and then a helper of Chrome gets stuck while it starts and stays behind. The folder is ours alone, so its name finds only ours.
async fn clean(folder: &Path) {
    if cfg!(unix) {
        let _ = Command::new("pkill")
            .args(["-KILL", "-f"])
            .arg(folder)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
    for n in 1..=5 {
        match tokio::fs::remove_dir_all(folder).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => sleep(Duration::from_millis(100 * n)).await,
            _ => return,
        }
    }
}

/// Waits on a pipe that only we hold open. When it closes, we are gone, however that happened (a crash, a `kill -9`), and the browser has to go too.
/// Programs that use an MCP server often end it the hard way, so this is no rare case.
#[cfg(unix)]
const WATCH: &str =
    r#"trap "" HUP; read -r _; kill -9 "$BROWSER"; if [ -n "$FOLDER" ]; then pkill -9 -f "$FOLDER"; sleep 1; rm -rf "$FOLDER"; fi"#;

#[cfg(unix)]
fn watch_over(child: &Child, folder: Option<&Path>) -> Option<Child> {
    let mut c = Command::new("/bin/sh");
    c.args(["-c", WATCH, "pacenote-watch"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    // a group of its own, so that Ctrl-C in the terminal does not end the watcher too
    c.process_group(0).env_clear().env("PATH", std::env::var_os("PATH").unwrap_or_default());
    c.env("BROWSER", child.id()?.to_string()).env("FOLDER", folder.unwrap_or(Path::new(""))).spawn().ok()
}

#[cfg(not(unix))]
fn watch_over(_: &Child, _: Option<&Path>) -> Option<Child> {
    None
}
