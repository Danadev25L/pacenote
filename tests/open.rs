//! Opening pages, in Lightpanda or (with `TEST_BROWSER=chrome`) in Chrome, and everything that can go wrong with it.
mod site;

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use futures_util::future::join_all;
use pacenote::Kind;
use pacenote::engine::{Browser, Engine, Launch, Open, Page, install_lightpanda};
use serde_json::json;
use site::Site;

async fn page() -> Page {
    site::browser().await.new_page(Open::default()).await.expect("a page")
}

/// A browser that belongs to one test alone
async fn own(pages: Option<usize>) -> Browser {
    Browser::launch(Launch { browser: Some(site::engine()), pages, ..Default::default() }).await.expect("a browser")
}

#[test]
fn opens_a_page_and_reads_it() {
    site::run(async {
        let (site, page) = (Site::start().await, page().await);
        let at = page.goto(&site.url).await.expect("the start");
        assert_eq!((at.title.as_str(), at.status, at.wall.as_str()), ("Start", Some(200), ""));
        assert_eq!(at.url, format!("{}/", site.url));
        let snap = page.index().await.expect("a snapshot");
        assert!(snap.nodes.iter().any(|n| n.k == Kind::Heading && n.n == "Test shop"));
        assert_eq!(snap.nodes.iter().filter(|n| n.r == "link").count(), 3);
        assert_eq!(page.goto(&format!("{}/broken", site.url)).await.expect("an error page").status, Some(500));
        assert_eq!(page.visited().len(), 2);
        page.close().await;
        assert!(page.closed() && page.index().await.is_err());
    });
}

#[test]
fn an_address_that_is_only_new_behind_the_hash_keeps_the_page() {
    site::run(async {
        let (site, page) = (Site::start().await, page().await);
        page.goto(&format!("{}/form", site.url)).await.expect("the form");
        let t = Instant::now();
        let at = page.goto(&format!("{}/form#wishes", site.url)).await.expect("the same form");
        assert_eq!((at.url, at.status), (format!("{}/form#wishes", site.url), Some(200)));
        assert!(t.elapsed() < Duration::from_secs(3), "waited for a page that never loads");
        assert_eq!(page.goto(&format!("{}/nothing-here", site.url)).await.expect("an error page").status, Some(404));
        page.close().await;
    });
}

#[test]
fn goes_back_and_forward() {
    site::run(async {
        let (site, page) = (Site::start().await, page().await);
        for path in ["/form", "/zoo"] {
            page.goto(&format!("{}{path}", site.url)).await.expect("the page");
        }
        page.history(-1).await.expect("the page before");
        assert_eq!(page.here().await.expect("a place").title, "Form");
        page.history(1).await.expect("the page after");
        assert_eq!(page.here().await.expect("a place").title, "Zoo");
        assert_eq!(page.visited(), ["/form", "/zoo", "/form", "/zoo"].map(|path| format!("{}{path}", site.url)));
        page.close().await;
    });
}

#[test]
fn more_pages_than_there_are_places_wait_for_their_turn() {
    site::run(async {
        let (site, small) = (Site::start().await, own(Some(2)).await);
        let most = AtomicUsize::new(0);
        let titles = join_all((0..9).map(async |_| {
            let page = small.new_page(Open::default()).await.expect("a page");
            most.fetch_max(small.pages(), Ordering::Relaxed);
            let at = page.goto(&format!("{}/form", site.url)).await.expect("the form");
            page.close().await;
            at.title
        }));
        assert_eq!(titles.await, ["Form"; 9]);
        assert_eq!((most.into_inner(), small.pages()), (2, 0));
        let _two = [small.new_page(Open::default()).await.expect("a page"), small.new_page(Open::default()).await.expect("a page")];
        let (third, ()) = tokio::join!(small.new_page(Open::default()), async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            small.close().await;
        });
        assert_eq!(third.err().expect("no page").text, "the browser closed the connection");
    });
}

#[test]
fn starts_with_a_saved_sign_in() {
    site::run(async {
        let (site, browser) = (Site::start().await, site::browser().await);
        let mut state = json!({ "cookies": [{ "name": "me", "value": "ana", "domain": "127.0.0.1", "path": "/" }] });
        state["storage"][&site.url] = json!({ "seat": "12 \"A\"" });
        let page = browser.new_page(Open { state: Some(state), ..Default::default() }).await.expect("a page");
        page.goto(&site.url).await.expect("the start");
        assert_eq!(page.eval("[document.cookie, localStorage.seat]").await.expect("both"), json!(["me=ana", "12 \"A\""]));
        let saved = page.save_state().await.expect("the state");
        assert!(saved["cookies"].as_array().expect("a list").iter().any(|c| c["name"] == "me" && c["value"] == "ana"));
        assert_eq!(saved["storage"][&site.url], json!({ "seat": "12 \"A\"" }));
        page.close().await;
        let other = browser.new_page(Open::default()).await.expect("a page");
        other.goto(&site.url).await.expect("the start");
        assert_eq!(other.eval("document.cookie").await.expect("cookies"), "", "a page without the sign-in does not have it");
        other.close().await;
    });
}

#[test]
fn whoever_waits_for_a_page_can_be_stopped() {
    site::run(async {
        let (site, page) = (Site::start().await, page().await);
        let t = Instant::now();
        let address = format!("{}/silent", site.url);
        let (at, ()) = tokio::join!(page.goto(&address), async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            page.halt("that is enough");
        });
        assert_eq!(at.expect_err("no page").text, "that is enough");
        assert!(t.elapsed() < Duration::from_secs(1), "it took {:?}", t.elapsed());
        assert_eq!(page.eval("1").await.expect_err("nothing new can begin").text, "that is enough");
        assert_eq!(page.rest(1).await.expect_err("nothing new can begin").text, "that is enough");
        page.halt("");
        assert_eq!(page.goto(&format!("{}/form", site.url)).await.expect("the form").title, "Form");
        page.close().await;
    });
}

#[test]
fn a_website_that_never_answers_does_not_hold_us_up() {
    site::run(async {
        let (site, page) = (Site::start().await, page().await);
        let e = page.goto_within(&format!("{}/silent", site.url), 500).await.expect_err("no page");
        assert_eq!(e.text, "Page.navigate took longer than 5.5 s");
        assert_eq!(page.goto(&format!("{}/form", site.url)).await.expect("the form").title, "Form");
        page.close().await;
    });
}

#[test]
fn takes_a_picture() {
    site::run(async {
        let (site, page) = (Site::start().await, page().await);
        page.goto(&site.url).await.expect("the start");
        assert!(page.screenshot().await.expect("a picture").starts_with(b"\x89PNG"));
        page.close().await;
    });
}

#[test]
fn notices_that_the_browser_has_ended() {
    site::run(async {
        let browser = own(None).await;
        let page = browser.new_page(Open::default()).await.expect("a page");
        assert!(!browser.gone() && !page.closed());
        kill(browser.pid().expect("a process"), "-KILL");
        within(5, || browser.gone() && page.closed()).await;
        assert_eq!(page.index().await.expect_err("nobody is there").text, "the browser closed the connection");
        let none = browser.new_page(Open::default()).await.err().expect("no page").text;
        assert!(none.starts_with("cannot reach the browser: ws://127.0.0.1:"), "{none}");
        browser.close().await;
    });
}

/// Sends a signal to a program. `-0` only asks whether it is there.
fn kill(pid: u32, signal: &str) -> bool {
    let told = Command::new("/bin/kill").args([signal, &pid.to_string()]).stderr(Stdio::null()).status();
    told.expect("kill").success()
}

async fn within(seconds: u64, done: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(seconds);
    while !done() {
        assert!(Instant::now() < end, "nothing happened within {seconds} s");
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
}

/// Not a test of its own: the next one starts it as a program and ends it the hard way.
#[test]
#[ignore = "the next test uses it"]
fn a_program_with_a_browser() {
    site::run(async {
        println!("\nbrowser {}", site::browser().await.pid().expect("a process"));
        std::future::pending::<()>().await;
    });
}

#[test]
fn a_browser_does_not_outlive_us_however_we_end() {
    let this = std::env::current_exe().expect("this program");
    let mut program = Command::new(this);
    let program = program.args(["--ignored", "--exact", "a_program_with_a_browser", "--nocapture"]);
    let mut program = program.stdout(Stdio::piped()).spawn().expect("a program");
    let said = BufReader::new(program.stdout.take().expect("its words")).lines().map_while(|l| l.ok());
    let pid = said.filter_map(|l| l.strip_prefix("browser ")?.parse().ok()).next().expect("a number");
    assert!(kill(pid, "-0"));
    program.kill().expect("the end");
    program.wait().expect("the end");
    site::run(within(5, || !kill(pid, "-0")));
}

/// Set `XDG_CACHE_HOME` to an empty folder, or else it finds the one that is already there.
#[test]
#[ignore = "downloads 90 MB"]
fn downloads_lightpanda() {
    site::run(async {
        let path = install_lightpanda(None).await.expect("a download");
        let browser = Launch { browser: Some(Engine::Lightpanda), path: Some(path.clone()), ..Default::default() };
        let browser = Browser::launch(browser).await.expect("a browser");
        assert_eq!(browser.new_page(Open::default()).await.expect("a page").eval("6 * 7").await.expect("a number"), 42);
        browser.close().await;
        println!("{}", path.display());
    });
}
