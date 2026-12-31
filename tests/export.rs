//! What leaves the program: the script for Playwright, and the replay of a run.
mod site;

use pacenote::engine::Open;
use pacenote::export::as_playwright;
use pacenote::trace::{Did, Ended, Entry, Trace, report};
use pacenote::trail::Route;
use serde::Deserialize;
use serde_json::json;
use site::Site;

/// A route, and the script that version 1 made of it
#[derive(Deserialize)]
struct Case {
    origin: String,
    route: Route,
    code: String,
}

#[test]
fn a_learned_way_becomes_the_same_script_as_in_version_1() {
    let all: Vec<Case> = serde_json::from_str(include_str!("export/routes.json")).expect("the routes");
    assert_eq!(all.len(), 3);
    for c in &all {
        assert_eq!(as_playwright(&c.route, &c.origin), c.code, "{}", c.route.goal);
    }
    site::run(async {
        let page = site::browser().await.new_page(Open::default()).await.expect("a page");
        for c in &all {
            let code = as_playwright(&c.route, &c.origin).replace("export ", "");
            page.eval_with("(code) => { new Function(code); }", json!([code])).await.expect("a script without mistakes");
        }
        page.close().await;
    });
}

#[test]
fn the_replay_shows_what_a_website_says_as_text_and_never_as_a_part_of_the_page() {
    let nasty = "</script><script>window.bad=1</script><img src=x onerror=\"window.bad=1\"><!--";
    let step = Entry {
        n: 1,
        url: format!("http://shop.example/{nasty}"),
        title: nasty.to_string(),
        view: format!("PAGE: {nasty}"),
        said: format!("click 1 {nasty}"),
        did: vec![Did { say: format!("clicked \"{nasty}\""), ok: true, ..Default::default() }],
        ..Default::default()
    };
    let trace = Trace {
        goal: format!("Say {nasty}"),
        steps: vec![step],
        result: Some(Ended { ok: true, answer: format!("done {nasty}"), ..Default::default() }),
        flagged: vec![nasty.to_string()],
        ..Default::default()
    };
    let html = report(&[trace], "");
    assert_eq!(html.matches("</script>").count(), html.matches("<script").count());
    assert!(!html.contains("<img") && !html.contains("window.bad=1</script>"));
    assert!(html.contains("default-src 'none'"));
    site::run(async {
        let site = Site::start().await;
        site.add("/replay", site::HTML, html);
        let before = "window.errors = []; addEventListener('error', (e) => errors.push(e.message));".to_string();
        let open = Open { before: vec![before], ..Default::default() };
        let page = site::browser().await.new_page(open).await.expect("a page");
        page.goto(&format!("{}/replay", site.url)).await.expect("the replay");
        assert_eq!(page.eval("[window.bad ?? null, window.errors]").await.expect("both"), json!([null, []]));
        let seen = page.eval("[document.body.textContent, document.images.length]").await.expect("both");
        assert!(seen[0].as_str().is_some_and(|t| t.contains("<img src=x onerror")));
        assert_eq!(seen[1], 0);
        page.close().await;
    });
}
