//! Finding a browser on this computer, or downloading Lightpanda.

use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::fs;
use tokio::io::AsyncWriteExt;

use super::{LIGHTPANDA_VERSION, Say};
use crate::net;
use crate::types::{Error, Result};

/// If nothing more comes for so long, a download has broken off.
const PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 60 });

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

/// Downloads the official Lightpanda build for this computer and checks it.
pub async fn install_lightpanda(say: Option<Say>) -> Result<PathBuf> {
    let to = cached();
    if to.exists() {
        return Ok(to);
    }
    let key = computer();
    let Some((_, name, sum)) = RELEASE.iter().find(|r| r.0 == key) else {
        return Err(Error::new(format!("Lightpanda has no build for {key}. On Windows use WSL, or run with --browser chrome.")));
    };
    if let Some(say) = say {
        say(&format!("Downloading Lightpanda {LIGHTPANDA_VERSION} (about 90 MB, once)…"));
    }
    let url = format!("https://github.com/lightpanda-io/browser/releases/download/{LIGHTPANDA_VERSION}/{name}");
    download(&url, sum, &to).await?;
    Ok(to)
}

async fn download(url: &str, sum: &str, to: &Path) -> Result<()> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder).await?;
    }
    let part = PathBuf::from(format!("{}.{}.part", to.display(), std::process::id()));
    let done = fetch(url, sum, &part).await;
    if done.is_err() {
        let _ = fs::remove_file(&part).await;
    }
    done?;
    #[cfg(unix)]
    fs::set_permissions(&part, std::os::unix::fs::PermissionsExt::from_mode(0o755)).await?;
    Ok(fs::rename(&part, to).await?)
}

async fn fetch(url: &str, sum: &str, part: &Path) -> Result<()> {
    let failed = |e: reqwest::Error| {
        let why = if e.is_timeout() { "it stood still. Please try it again.".into() } else { e.without_url().to_string() };
        Error::new(format!("Download failed: {why}"))
    };
    let web = net::client(|| reqwest::Client::builder().read_timeout(PATIENCE))?;
    let mut answer = web.get(url).send().await.map_err(failed)?;
    if !answer.status().is_success() {
        return Err(Error::new(format!("Download failed: HTTP {}", answer.status().as_u16())));
    }
    let mut file = fs::File::create(part).await?;
    let mut hash = Sha256::new();
    while let Some(piece) = answer.chunk().await.map_err(failed)? {
        hash.update(&piece);
        file.write_all(&piece).await?;
    }
    file.flush().await?;
    let is: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if is != sum {
        return Err(Error::new("The Lightpanda download does not match its official checksum, so it was thrown away."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    /// A website for one visitor. It promises five letters, and whoever does not get all of them has to wait.
    async fn site(status: &'static str, body: &'static str) -> String {
        let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let url = format!("http://{}/", door.local_addr().expect("an address"));
        tokio::spawn(async move {
            let (mut guest, _) = door.accept().await.expect("a visitor");
            let _ = guest.read(&mut [0; 4096]).await;
            let _ = guest.write_all(format!("HTTP/1.1 {status}\r\ncontent-length: 5\r\nconnection: close\r\n\r\n{body}").as_bytes()).await;
            if body.len() < 5 {
                std::future::pending::<()>().await;
            }
        });
        url
    }

    #[tokio::test]
    async fn a_download_is_only_kept_if_its_checksum_is_right() {
        let folder = std::env::temp_dir().join(format!("pacenote-find-{}", std::process::id()));
        let to = folder.join("program");
        let sum = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        let wrong = download(&site("200 OK", "hello").await, &sum.replace('2', "3"), &to).await.expect_err("another checksum");
        assert_eq!(wrong.text, "The Lightpanda download does not match its official checksum, so it was thrown away.");
        let none = download(&site("404 Not Found", "sorry").await, sum, &to).await.expect_err("no file");
        assert_eq!(none.text, "Download failed: HTTP 404");
        let half = download(&site("200 OK", "hel").await, sum, &to).await.expect_err("half a file");
        assert_eq!(half.text, "Download failed: it stood still. Please try it again.");
        assert_eq!(std::fs::read_dir(&folder).expect("a folder").count(), 0, "nothing stays behind");
        download(&site("200 OK", "hello").await, sum, &to).await.expect("the right file");
        assert_eq!(std::fs::read(&to).expect("a file"), b"hello");
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&to.metadata().expect("a file").permissions()) & 0o777, 0o755);
        std::fs::remove_dir_all(&folder).expect("an empty place");
    }
}
