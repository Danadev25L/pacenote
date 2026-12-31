//! Finding a browser on this computer, or downloading Lightpanda.

use std::fs::{File, TryLockError};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use reqwest::{StatusCode, header};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::time::sleep;
use tokio::{fs, task};

use super::{LIGHTPANDA_VERSION, Say};
use crate::net;
use crate::types::{Error, Result};

/// If nothing more comes for so long, the connection has broken off, and the download goes on with a new one.
const PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 20 });

/// So often in a row it may break off without anything new, once something has arrived. Before that it is twice.
const BREAKS: u32 = if cfg!(test) { 3 } else { 6 };

/// About so many megabytes Lightpanda has.
const SIZE: u64 = 90;

/// Official release files and their SHA-256, so a changed download is refused.
/// For Linux it is always the build that brings everything along. The other one is no faster and
/// only starts on systems with glibc 2.38 or newer, so not on Debian 12, Ubuntu 22.04 or Alpine.
const RELEASE: [(&str, &str, &str); 4] = [
    ("darwin-arm64", "lightpanda-aarch64-macos", "0abcfce928daa82d7ff7235351abc5b3f4fe906f5ce7a87d3765cced1e01ca53"),
    ("darwin-x64", "lightpanda-x86_64-macos", "3e7f8263e25054db26b8c666ea1c6628aa077190686737d2474baaa47c33d340"),
    ("linux-x64", "lightpanda-x86_64-linux-musl", "4ca13ed80b1c0d5b144405874e17561bc3fac99ed2d8d64458ebc2d591f2e42e"),
    ("linux-arm64", "lightpanda-aarch64-linux-musl", "268c9038ea8cdc0764a1fd55bbaa036bc22fed42722f7a948cfcaa3af4c9130b"),
];

fn env(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

fn cached() -> PathBuf {
    env("XDG_CACHE_HOME").unwrap_or_else(|| home().join(".cache")).join("pacenote").join(format!("lightpanda-{LIGHTPANDA_VERSION}"))
}

/// A program that can be started by its name alone
fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&env("PATH")?).map(|folder| folder.join(name)).find(|p| p.exists())
}

fn first(places: impl IntoIterator<Item = Option<PathBuf>>) -> Option<PathBuf> {
    places.into_iter().flatten().find(|p| p.exists())
}

/// Where Lightpanda is on this computer, if it is there
pub fn find_lightpanda() -> Option<PathBuf> {
    let old = home().join(".cache").join("lightpanda-node").join("lightpanda");
    first([env("PACENOTE_BROWSER"), env("LIGHTPANDA_EXECUTABLE_PATH"), on_path("lightpanda"), Some(cached()), Some(old)])
}

/// Where Chrome is on this computer, if it is there
pub fn find_chrome() -> Option<PathBuf> {
    let mac = |app: &str| Some(format!("/Applications/{app}.app/Contents/MacOS/{app}").into());
    let named = ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser"].map(on_path);
    let windows =
        ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"].map(|v| Some(env(v)?.join(r"Google\Chrome\Application\chrome.exe")));
    let places = [env("CHROME_PATH"), mac("Google Chrome"), mac("Chromium"), mac("Brave Browser")];
    first(places.into_iter().chain(named).chain(windows))
}

/// The name of this kind of computer, such as `linux-arm64`
fn computer() -> String {
    let system = match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    };
    let chip = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        other => other,
    };
    format!("{system}-{chip}")
}

/// Is there a Lightpanda for this kind of computer? For Windows there is none.
pub fn has_lightpanda() -> bool {
    let key = computer();
    RELEASE.iter().any(|r| r.0 == key)
}

/// Downloads the official Lightpanda build for this computer and checks it. If it is stopped, the next call goes on from there.
pub async fn install_lightpanda(say: Option<Say>) -> Result<PathBuf> {
    let to = cached();
    if to.exists() {
        return Ok(to);
    }
    let key = computer();
    let Some((_, name, sum)) = RELEASE.iter().find(|r| r.0 == key) else {
        return Err(Error::new(format!("Lightpanda has no build for {key}. On Windows use WSL, or run with --browser chrome.")));
    };
    if let Some(say) = &say {
        say(&format!("Downloading Lightpanda {LIGHTPANDA_VERSION} (about {SIZE} MB, once)…"));
    }
    let url = format!("https://github.com/lightpanda-io/browser/releases/download/{LIGHTPANDA_VERSION}/{name}");
    download(&url, sum, &to, say.as_ref()).await?;
    Ok(to)
}

/// How much of Lightpanda has arrived, in words
pub(super) fn so_far() -> String {
    format!("{} of about {SIZE} MB are here", (size(&beside(&cached(), "part")) / 1_000_000).min(SIZE))
}

fn beside(to: &Path, end: &str) -> PathBuf {
    PathBuf::from(format!("{}.{end}", to.display()))
}

fn size(file: &Path) -> u64 {
    file.metadata().map_or(0, |m| m.len())
}

async fn download(url: &str, sum: &str, to: &Path, say: Option<&Say>) -> Result<()> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder).await?;
    }
    let (part, door) = (beside(to, "part"), beside(to, "lock"));
    // If several programs want it at the same moment, one of them loads it and the others wait.
    let lock = File::create(&door)?;
    while let Err(TryLockError::WouldBlock) = lock.try_lock() {
        sleep(Duration::from_millis(200)).await;
    }
    if to.exists() {
        return Ok(());
    }
    load(url, &part, say).await?;
    let file = part.clone();
    if task::spawn_blocking(move || sum_of(&file)).await.map_err(|e| Error::new(e.to_string()))?? != sum {
        let _ = fs::remove_file(&part).await;
        return Err(Error::new("The Lightpanda download does not match its official checksum, so it was thrown away."));
    }
    #[cfg(unix)]
    fs::set_permissions(&part, std::os::unix::fs::PermissionsExt::from_mode(0o755)).await?;
    fs::rename(&part, to).await?;
    let _ = fs::remove_file(&door).await;
    Ok(())
}

/// Why a download has stopped. `passing` is what may be over at the next try.
struct Broken {
    why: String,
    passing: bool,
}

impl From<reqwest::Error> for Broken {
    fn from(e: reqwest::Error) -> Self {
        let passing = !e.is_builder() && !e.is_redirect();
        Broken { why: if e.is_timeout() { "it stood still".to_string() } else { e.without_url().to_string() }, passing }
    }
}

impl From<std::io::Error> for Broken {
    fn from(e: std::io::Error) -> Self {
        Broken { why: e.to_string(), passing: false }
    }
}

/// Loads the rest of a file, over as many connections as that takes.
async fn load(url: &str, part: &Path, say: Option<&Say>) -> Result<()> {
    let web = net::client(|| reqwest::Client::builder().connect_timeout(PATIENCE).read_timeout(PATIENCE))?;
    let (first, mut breaks) = (size(part), 0);
    loop {
        let had = size(part);
        let Err(broken) = more(&web, url, part, say).await else { return Ok(()) };
        breaks = if size(part) > had { 0 } else { breaks + 1 };
        if !broken.passing || breaks >= if size(part) > first { BREAKS } else { 2 } {
            let kept = if size(part) > 0 { " What has arrived is kept, so please try it again." } else { "" };
            return Err(Error::new(format!("Download failed: {}.{kept}", broken.why.trim_end_matches('.'))));
        }
        sleep(Duration::from_secs(1 << breaks.min(3))).await;
    }
}

/// One connection. What it brings is added to the file.
async fn more(web: &reqwest::Client, url: &str, part: &Path, say: Option<&Say>) -> std::result::Result<(), Broken> {
    let had = size(part);
    let ask = web.get(url);
    let mut answer = if had > 0 { ask.header(header::RANGE, format!("bytes={had}-")) } else { ask }.send().await?;
    let status = answer.status();
    if had > 0 && status == StatusCode::RANGE_NOT_SATISFIABLE {
        // There is nothing after this.
        return Ok(());
    }
    if !status.is_success() {
        let passing = status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS;
        return Err(Broken { why: format!("HTTP {}", status.as_u16()), passing });
    }
    // Some proxies always send everything. Then it begins again.
    let on = status == StatusCode::PARTIAL_CONTENT;
    let mut file = fs::OpenOptions::new().create(true).write(true).append(on).truncate(!on).open(part).await?;
    let mut here = if on { had } else { 0 };
    let all = here + answer.content_length().unwrap_or(0);
    let mut told = (here, Instant::now());
    loop {
        let piece = answer.chunk().await;
        if let Ok(Some(piece)) = &piece {
            file.write_all(piece).await?;
            here += piece.len() as u64;
        }
        if here >= told.0 + 10_000_000 && told.1.elapsed() > Duration::from_secs(5) {
            told = (here, Instant::now());
            if let Some(say) = say.filter(|_| all > here) {
                say(&format!("{} of {} MB", here / 1_000_000, all / 1_000_000));
            }
        }
        if !matches!(piece, Ok(Some(_))) {
            file.flush().await?;
            return piece.map(|_| ()).map_err(Broken::from);
        }
    }
}

fn sum_of(file: &Path) -> std::io::Result<String> {
    let (mut file, mut hash, mut piece) = (File::open(file)?, Sha256::new(), vec![0; 1 << 20]);
    loop {
        match file.read(&mut piece)? {
            0 => return Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect()),
            n => hash.update(&piece[..n]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::AsyncReadExt;

    const HELLO: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    /// How a website answers one visitor: the status, the headers, what it sends, and whether it then hangs up or stands still
    type Answer = (&'static str, &'static str, &'static str, bool);

    const ALL: Answer = ("200 OK", "content-length: 5", "hello", true);
    const REST: Answer = ("206 Partial Content", "content-length: 2\r\ncontent-range: bytes 3-4/5", "lo", true);

    /// A website for as many visitors as there are answers. It writes down from where each of them wanted to go on.
    async fn site(answers: &[Answer]) -> (String, Arc<Mutex<Vec<String>>>) {
        let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let url = format!("http://{}/", door.local_addr().expect("an address"));
        let (asked, answers) = (Arc::new(Mutex::new(Vec::new())), answers.to_vec());
        let book = asked.clone();
        tokio::spawn(async move {
            let mut guests = Vec::new();
            for (status, headers, body, ends) in answers {
                let (mut guest, _) = door.accept().await.expect("a visitor");
                let mut said = [0; 4096];
                let n = guest.read(&mut said).await.expect("a question");
                let said = String::from_utf8_lossy(&said[..n]).to_lowercase();
                let range = said.lines().find_map(|l| l.strip_prefix("range: ")).unwrap_or("everything").to_string();
                book.lock().expect("the book").push(range);
                let _ = guest.write_all(format!("HTTP/1.1 {status}\r\n{headers}\r\nconnection: close\r\n\r\n{body}").as_bytes()).await;
                if !ends {
                    guests.push(guest);
                }
            }
            std::future::pending::<()>().await;
        });
        (url, asked)
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("pacenote-find-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    /// What lies beside the program, without the lock
    fn left(folder: &Path) -> Vec<String> {
        let names = std::fs::read_dir(folder).expect("a folder").map(|f| f.expect("a file").file_name().into_string().expect("a name"));
        names.filter(|n| !n.ends_with(".lock")).collect()
    }

    #[tokio::test]
    async fn a_download_is_only_kept_if_its_checksum_is_right() {
        let folder = folder("sum");
        let to = folder.join("program");
        let wrong = download(&site(&[ALL]).await.0, &HELLO.replace('2', "3"), &to, None).await.expect_err("another checksum");
        assert_eq!(wrong.text, "The Lightpanda download does not match its official checksum, so it was thrown away.");
        let none =
            download(&site(&[("404 Not Found", "content-length: 5", "sorry", true)]).await.0, HELLO, &to, None).await.expect_err("no file");
        assert_eq!(none.text, "Download failed: HTTP 404.");
        assert!(left(&folder).is_empty(), "nothing stays behind");
        download(&site(&[ALL]).await.0, HELLO, &to, None).await.expect("the right file");
        assert_eq!(std::fs::read(&to).expect("a file"), b"hello");
        assert_eq!(std::fs::read_dir(&folder).expect("a folder").count(), 1, "not even the lock");
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&to.metadata().expect("a file").permissions()) & 0o777, 0o755);
        std::fs::remove_dir_all(&folder).expect("an empty place");
    }

    #[tokio::test]
    async fn a_download_that_breaks_off_goes_on_from_there() {
        let folder = folder("breaks");
        let to = folder.join("program");
        // It hangs up in the middle, is out of order once, and stands still once.
        let busy = ("503 Service Unavailable", "content-length: 0", "", true);
        let (url, asked) =
            site(&[("200 OK", "content-length: 5", "he", true), busy, ("206 Partial Content", "content-length: 3", "l", false), REST])
                .await;
        download(&url, HELLO, &to, None).await.expect("the whole file");
        assert_eq!(std::fs::read(&to).expect("a file"), b"hello");
        assert_eq!(*asked.lock().expect("the book"), ["everything", "bytes=2-", "bytes=2-", "bytes=3-"]);
        std::fs::remove_dir_all(&folder).expect("an empty place");
    }

    #[tokio::test]
    async fn what_has_arrived_is_kept_for_the_next_try() {
        let folder = folder("kept");
        let to = folder.join("program");
        let (url, _) = site(&[("200 OK", "content-length: 5", "hel", false), ("403 Forbidden", "content-length: 0", "", true)]).await;
        let half = download(&url, HELLO, &to, None).await.expect_err("half a file");
        assert_eq!(half.text, "Download failed: HTTP 403. What has arrived is kept, so please try it again.");
        assert_eq!(left(&folder), ["program.part"]);
        let (url, asked) = site(&[REST]).await;
        download(&url, HELLO, &to, None).await.expect("the rest");
        assert_eq!(
            (std::fs::read(&to).expect("a file"), asked.lock().expect("the book").clone()),
            (b"hello".to_vec(), vec!["bytes=3-".to_string()])
        );
        // A proxy that knows nothing of parts sends everything again.
        std::fs::rename(&to, beside(&to, "part")).expect("the file as a part");
        std::fs::write(beside(&to, "part"), "hex").expect("a part");
        download(&site(&[ALL]).await.0, HELLO, &to, None).await.expect("everything again");
        // It was all there, only nobody had looked at it.
        std::fs::rename(&to, beside(&to, "part")).expect("the file as a part");
        download(&site(&[("416 Range Not Satisfiable", "content-length: 0", "", true)]).await.0, HELLO, &to, None)
            .await
            .expect("nothing more to load");
        assert_eq!(std::fs::read(&to).expect("a file"), b"hello");
        std::fs::remove_dir_all(&folder).expect("an empty place");
    }

    #[tokio::test]
    async fn two_at_once_load_it_only_once() {
        let folder = folder("two");
        let to = folder.join("program");
        let (url, asked) = site(&[ALL]).await;
        let (a, b) = tokio::join!(download(&url, HELLO, &to, None), download(&url, HELLO, &to, None));
        a.and(b).expect("the file for both");
        assert_eq!(asked.lock().expect("the book").len(), 1);
        std::fs::remove_dir_all(&folder).expect("an empty place");
    }
}
