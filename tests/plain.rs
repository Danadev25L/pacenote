//! The plain reader shows a page the way most AI agents get it today: as the snapshot of Playwright.
//! Unsnag's visitors read with it, and their numbers are only fair if nothing is missing and nothing is added.
//! So Playwright 1.66.1 has read the pages in `tests/plain` in Chrome, and every line has to be the same.
mod site;

use std::collections::HashSet;

use pacenote::engine::Open;
use pacenote::js;

/// `called` gives the role and the name that stand in the lines.
async fn names_are_the_same(page: &pacenote::engine::Page, text: &str) {
    let line = js::re(r#"^ *- (\w+)(?: "((?:[^"\\]|\\.)*)")?(?: \[[^\]]*\])* \[ref=(\d+)\]"#, "m");
    let lines: Vec<_> = line.captures_iter(text).collect();
    let numbers: Vec<u32> = lines.iter().map(|c| c[3].parse().expect("a number")).collect();
    let called = page.called(&numbers).await.expect("roles and names");
    assert!(called.len() == lines.len() && lines.len() > 3, "{} of {}", called.len(), lines.len());
    for (c, (role, name, _)) in lines.iter().zip(&called).filter(|(c, _)| &c[1] != "iframe") {
        assert_eq!(&c[1], if role.is_empty() { "generic" } else { role }, "{}", &c[0]);
        // The line has no name if the lines below it say the same.
        if let Some(theirs) = c.get(2) {
            assert_eq!(theirs.as_str().replace("\\\"", "\"").replace("\\\\", "\\"), *name);
        }
    }
}

/// Opens a page and compares what we read with what Playwright has read.
fn like_playwright(name: &str, body: &str, theirs: &str) {
    site::run(async {
        let (site, browser) = (site::Site::start().await, site::browser().await);
        let path = format!("/{name}");
        site.add(&path, site::HTML, format!("<!doctype html><html lang=\"en\"><title>{path}</title><body>{body}"));
        let page = browser.new_page(Open { plain: true, ..Default::default() }).await.expect("a page");
        page.goto(&format!("{}{path}", site.url)).await.expect("the page");
        let snap = page.index().await.expect("a snapshot");
        let text = snap.lines.clone().unwrap_or_default().join("\n");
        names_are_the_same(&page, &text).await;
        page.close().await;
        // The numbers differ, everything else must not.
        let number = js::re(r"\[ref=(\d+)\]", "");
        let ours = number.replace_all(&text, "[ref]").replace(&site.url, "{site}");
        assert_eq!(ours.lines().collect::<Vec<_>>(), theirs.lines().collect::<Vec<_>>());
        // Whoever reads a number can use it.
        let known: HashSet<_> = snap.nodes.iter().map(|n| n.i.to_string()).collect();
        let lost: Vec<_> = number.captures_iter(&text).filter(|c| !known.contains(&c[1])).map(|c| c[0].to_string()).collect();
        assert!(lost.is_empty(), "nobody knows {lost:?}");
    });
}

/// Plain boxes, some of them to be pressed, and what is left out because it says nothing
#[test]
fn boxes() {
    like_playwright("boxes", include_str!("plain/boxes.html"), include_str!("plain/boxes.txt"));
}

/// Fields, lists, tables, states, and things that cannot be seen
#[test]
fn forms() {
    like_playwright("forms", include_str!("plain/forms.html"), include_str!("plain/forms.txt"));
}

/// Drawings: what is only there for other parts of them has no size.
#[test]
fn drawings() {
    like_playwright("drawings", include_str!("plain/drawings.html"), include_str!("plain/drawings.txt"));
}

/// Web components, frames, and a field that has the focus as soon as the page is there
#[test]
fn parts() {
    like_playwright("parts", include_str!("plain/parts.html"), include_str!("plain/parts.txt"));
}
