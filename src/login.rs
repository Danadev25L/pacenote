//! Saved sign-ins. A person signs in once by hand; after that Pacenote can start signed in.

use crate::guard::{family, host, is_private, whole};
use crate::trail::{home, place, write_private};
use crate::{Result, js};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// What was saved
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub file: PathBuf,
    pub cookies: usize,
}

/// One sign-in for all of example.com, whatever comes in front of it.
pub fn site_of(url: &str) -> String {
    let url = whole(url);
    let host = host(&url);
    if host.is_empty() || is_private(&host) { place(&url) } else { family(&host) }
}

fn file(home: &Path, url: &str) -> PathBuf {
    let name: String = site_of(url).chars().map(|c| if c.is_ascii_alphanumeric() || "_.-".contains(c) { c } else { '_' }).collect();
    home.join("logins").join(format!("{name}.json"))
}

/// The saved state for this address, as `Page::load_state` wants it.
pub fn load_login(url: &str) -> Option<Value> {
    load(&home(), url)
}

fn load(home: &Path, url: &str) -> Option<Value> {
    if url.is_empty() {
        return None;
    }
    serde_json::from_str(&js::mend(&std::fs::read_to_string(file(home, url)).ok()?)).ok()
}

/// Keeps the cookies of this site only, not those of everything that was open on the way.
pub fn save_login(url: &str, state: &Value) -> Result<Saved> {
    save(&home(), url, state)
}

fn save(home: &Path, url: &str, state: &Value) -> Result<Saved> {
    let site = site_of(url);
    let site = site.split(':').next().unwrap_or_default();
    let ours = |cookie: &&Value| {
        let domain = cookie["domain"].as_str().unwrap_or_default();
        let domain = domain.strip_prefix('.').unwrap_or(domain);
        domain == site || domain.strip_suffix(site).is_some_and(|sub| sub.ends_with('.'))
    };
    let cookies: Vec<Value> = state["cookies"].as_array().into_iter().flatten().filter(ours).cloned().collect();
    let saved = Saved { file: file(home, url), cookies: cookies.len() };
    let mut all = state.as_object().cloned().unwrap_or_default();
    all.insert("cookies".into(), Value::Array(cookies));
    let mut folder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
    folder.recursive(true).create(home.join("logins"))?;
    write_private(&saved.file, &Value::Object(all).to_string())?;
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn one_sign_in_counts_for_a_whole_website() {
        let same = ["https://shop.example.com/login?next=/", "example.com", "http://www.example.com:8080/", "EXAMPLE.com/a"];
        for url in same {
            assert_eq!(site_of(url), "example.com", "{url}");
        }
        assert_eq!(site_of("http://127.0.0.1:3000/a"), "127.0.0.1:3000");
        assert_eq!(site_of("localhost:3000"), "localhost:3000");
    }

    #[test]
    fn a_saved_sign_in_keeps_only_the_cookies_of_its_own_site_in_a_private_file() {
        let cookie = |name: &str, domain: &str| json!({ "name": name, "value": "1", "domain": domain });
        let all =
            [cookie("a", ".shop.example"), cookie("b", "login.shop.example"), cookie("c", ".ads.example"), cookie("d", "evilshop.example")];
        let state = json!({ "cookies": all, "places": { "https://shop.example": { "seen": "yes" } } });
        let home = std::env::temp_dir().join(format!("pacenote-login-{}", std::process::id()));
        let saved = save(&home, "https://www.shop.example/login", &state).expect("a file");
        assert_eq!(saved.cookies, 2);
        #[cfg(unix)]
        for (path, mode) in [(saved.file.as_path(), 0o600), (home.join("logins").as_path(), 0o700)] {
            let meta = std::fs::metadata(path).expect("it is there");
            assert_eq!(std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o777, mode, "{}", path.display());
        }
        let found = load(&home, "shop.example/orders").expect("the same site");
        assert_eq!(found["cookies"], json!([all[0], all[1]]));
        assert_eq!(found["places"], state["places"]);
        assert_eq!(load(&home, "https://ads.example"), None);
        assert_eq!(load(&home, ""), None);
        std::fs::remove_dir_all(&home).expect("our own folder");
    }
}
