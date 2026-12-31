//! What the reader finds on a page. The pages are in `tests/read`, those with a lot of text are made here.
mod site;

use std::collections::{HashMap, HashSet};

use futures_util::future::join_all;
use pacenote::compare::{compare, most, number};
use pacenote::engine::{Engine, Open, Page};
use pacenote::outline::{Outline, outline};
use pacenote::read::passages;
use pacenote::say::parse;
use pacenote::seek::seek;
use pacenote::trail::{Inputs, Print, spot};
use pacenote::{Cmd, Kind, Node, Snap, Verb, js};
use serde_json::{Value, json};
use tokio::sync::OnceCell;

macro_rules! files {
    ($($name:literal)*) => { [$((concat!("/", $name), include_str!(concat!("read/", $name, ".html")))),*] };
}
const PAGES: [(&str, &str); 14] =
    files!("small" "fonts" "drawn" "ticks" "imports" "folded" "seams" "mute" "menus" "cards" "picks" "plain" "alike" "towers");
const STYLES: [(&str, &str); 4] = [
    ("/outer.css", include_str!("read/outer.css")),
    ("/inner.css", include_str!("read/inner.css")),
    ("/paper.css", include_str!("read/paper.css")),
    ("/third.css", include_str!("read/third.css")),
];

/// Enough text to make a page long
fn filler() -> String {
    let one = |i| format!("<p>Paragraph {i} talks about gardens, bridges and old trains at some length, so that the page gets long.</p>");
    (0..160).map(one).collect()
}

/// Cards that stand three to a row
fn shop() -> String {
    let card = |n: u32| {
        let (letter, price) = (char::from(b'A' + (n % 26) as u8), 20 + n * 7 % 36);
        format!(
            "<div class=\"card\"><img src=\"x.png\" alt=\"photo\"><h3>Mug {letter}{n}</h3><p>£{price}.00</p><p>In stock</p><button>Add to cart</button></div>"
        )
    };
    let rows = (0..12).map(|r| format!("<div class=\"row\">{}</div>", (r * 3..r * 3 + 3).map(card).collect::<String>()));
    format!("<h1>Mugs</h1>{}{}", filler(), rows.collect::<String>())
}

/// Stories whose numbers have a row of their own
fn news() -> String {
    let words = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    let row = |(i, word)| {
        format!(
            "<tr><td>{}.</td><td><a href=\"/{i}\">Story number {word}</a></td></tr><tr><td colspan=2>{} points by sam {i} hours ago | <a href=\"/c{i}\">{} comments</a></td></tr>",
            i + 1,
            i * 37 % 100,
            i * 53 % 90
        )
    };
    format!("<table>{}</table>{}", words.iter().enumerate().map(row).collect::<String>(), filler())
}

struct All {
    site: site::Site,
    /// what the reader saw, by the path of the page. After " plain" it is what the plain reader saw.
    snaps: HashMap<String, Snap>,
}

/// The website with all pages, and all of them already read
async fn all() -> &'static All {
    static ALL: OnceCell<All> = OnceCell::const_new();
    ALL.get_or_init(async || {
        let site = site::Site::start().await;
        let mut pages: Vec<_> = PAGES.iter().map(|(path, body)| (*path, body.to_string())).collect();
        pages.extend([("/shop", shop()), ("/news", news())]);
        for (path, body) in &mut pages {
            if *path == "/towers" {
                body.push_str(&filler());
            }
            site.add(path, site::HTML, format!("<!doctype html><title>{path}</title>{body}"));
        }
        for (path, body) in STYLES {
            site.add(path, "text/css; charset=utf-8", body.into());
        }
        site.add("/bill.pdf", "application/pdf", "%PDF-1.4".into());
        site.add("/all.zip", "application/zip", "%PDF-1.4".into());
        let looks = join_all(pages.iter().map(async |(path, _)| {
            let page = open(&site, path).await;
            let mut seen = vec![(path.to_string(), page.index().await.expect("a snapshot"))];
            if ["/plain", "/drawn", "/mute"].contains(path) {
                seen.push((format!("{path} plain"), page.index_as(true).await.expect("a plain snapshot")));
            }
            page.close().await;
            seen
        }));
        let snaps = looks.await.into_iter().flatten().collect();
        All { site, snaps }
    })
    .await
}

fn snap(name: &str) -> &'static Snap {
    &site::run(all()).snaps[name]
}

async fn open(site: &site::Site, path: &str) -> Page {
    let page = site::browser().await.new_page(Open::default()).await.expect("a page");
    page.goto(&format!("{}{path}", site.url)).await.expect("the page");
    page
}

#[track_caller]
fn fits(text: &str, pattern: &str) {
    assert!(js::re(pattern, "").is_match(text), "/{pattern}/ is not in: {text}");
}

fn controls(s: &Snap) -> impl Iterator<Item = &Node> {
    s.nodes.iter().filter(|n| n.k == Kind::Control)
}

fn names(s: &Snap) -> Vec<&str> {
    controls(s).map(|n| n.n.as_str()).collect()
}

fn texts(s: &Snap) -> Vec<&str> {
    s.nodes.iter().filter(|n| n.k == Kind::Text).map(|n| n.t.as_str()).collect()
}

#[test]
fn a_file_is_not_a_web_page_and_whoever_opens_one_hears_that() {
    site::run(async {
        let site = &all().await.site;
        let page = open(site, "/bill.pdf").await;
        let said = "This is a file (application/pdf), not a web page. What is in it cannot be read here.";
        assert_eq!(texts(&page.index().await.expect("a snapshot")), [said]);
        // For a plain reader there is nothing, as with Playwright. And the next page is a normal one again.
        assert_eq!(page.index_as(true).await.expect("a plain snapshot").nodes, []);
        page.goto(&format!("{}/plain", site.url)).await.expect("the page");
        assert!(page.index().await.expect("a snapshot").nodes.len() > 5);
        // Chrome does not even open what it can only save.
        if page.browser().kind() == Engine::Chrome {
            let no = page.goto(&format!("{}/all.zip", site.url)).await.expect_err("a file");
            fits(&no.text, "is a file to download, not a web page");
        }
        page.close().await;
    });
}

#[test]
fn the_way_to_an_element_leads_to_this_one_and_to_no_other() {
    site::run(async {
        let page = open(&all().await.site, "/alike").await;
        let snap = page.index().await.expect("a snapshot");
        let buttons: Vec<_> = controls(&snap).filter(|n| n.r == "button").collect();
        let want = [
            "Card",
            "Page",
            "Deep",
            "Deeper",
            "First twin",
            "Second twin",
            "Own id",
            "Made id",
            "Part 1",
            "Part 2",
            "Framed",
            "Framed too",
            "Pay",
        ];
        assert_eq!(buttons.iter().map(|n| n.n.as_str()).collect::<Vec<_>>(), want);
        let mut ways = HashMap::new();
        for n in buttons {
            let print = page.call("fingerprint", json!([n.i])).await.expect("a fingerprint");
            let css = print["css"].as_str().expect("a way").to_string();
            assert_eq!(page.call("locate", json!([css])).await.expect("a number"), json!(n.i), "{}: {css}", n.n);
            ways.insert(n.n.as_str(), css);
        }
        assert_eq!([&ways["Page"], &ways["Own id"], &ways["First twin"]], ["body > button", "#own > button", "#twin > button"]);
        fits(&ways["Made id"], r"^p:nth-of-type\(4\) > button$");
        fits(&ways["Part 2"], r"^x-box:nth-of-type\(2\) >>> p > button$");
        fits(&ways["Framed too"], r"^iframe:nth-of-type\(1\) >>> body > button$");
        assert_eq!(ways["Pay"], "iframe#pay >>> button");
        for wrong in ["", "p >>> button", "a["] {
            assert_eq!(page.call("locate", json!([wrong])).await.expect("a number"), 0, "{wrong}");
        }
        page.close().await;
    });
}

#[test]
fn knows_the_columns_of_a_table_also_with_merged_cells_and_leaves_out_the_total() {
    let ask = |question| passages(snap("/towers"), question, 400.0, "");
    fits(&ask("Which tower has the most floors?"), r"ALL 6 rows[^\n]*\n- Floors: highest 1,030 \(Wide Hall\)");
    fits(&ask("Which tower is the oldest?"), r"- Opened: earliest March 9, 1971 \(Cone\)");
}

#[test]
fn compares_cards_that_stand_three_to_a_row() {
    let ask = |question| passages(snap("/shop"), question, 500.0, "");
    let text = ask("What is the cheapest mug?");
    fits(&text, r"ALL 36 rows[^\n]*\n- £: lowest £20\.00 \(Mug A0\)");
    fits(&ask("Which mugs cost less than £22?"), r"2 of 36 are less than £22: Mug A0 £20\.00; Mug F31 £21\.00");
    fits(&text, "rows that did not fit");
}

#[test]
fn finds_the_name_in_the_row_above_when_the_numbers_have_a_row_of_their_own() {
    let text = passages(snap("/news"), "Which story has the most points?", 500.0, "");
    fits(&text, r"- point: highest 99 points \([^)]*Story number eight\)|- point: highest \d+ points \([^)]*Story number");
}

#[test]
fn small_pages_are_read_as_a_whole_and_normal_questions_are_not_compared() {
    let whole = passages(snap("/small"), "When is the refund desk open?", 900.0, "");
    assert_eq!(whole, "# Desk\nThe refund desk is open on Tuesdays.");
    let text = passages(snap("/towers"), "In which city is the Dome?", 400.0, "");
    assert!(!text.contains("Worked out"), "{text}");
    fits(&text, "Dome Lima");
}

#[test]
fn numbers_and_comparing_words() {
    let all = ["2,717", "1.299,00", "0.55", "-118", "−10", "1.71E7", "12,5"].map(|x| number(x, false));
    assert_eq!(all, [2717.0, 1299.0, 0.55, -118.0, -10.0, 17_100_000.0, 12.5]);
    assert_eq!(number("1.299", true), 1299.0);
    assert!(number("3.4.5", false).is_nan());
    for q in ["the cheapest flight", "the newest version", "worst score", "more than 5 rooms", "under £20", "the best one"] {
        assert!(most(q), "{q}");
    }
    for q in ["a request for the forest", "my interests", "test the guest list", "over the bridge"] {
        assert!(!most(q), "{q}");
    }
    let row = pacenote::compare::Row { bits: vec!["a 1".into()], ..Default::default() };
    assert!(compare(None, &[&row], "most").is_none());
}

#[test]
fn sentences_between_commands_are_not_commands() {
    let verbs = |text| parse(text).cmds.iter().map(|c| c.verb).collect::<Vec<_>>();
    assert_eq!(verbs("Search PyPI for requests.\ntype 5 requests +enter"), [Verb::Type]);
    assert_eq!(verbs("Click 12\nType 13 Lisbon to Porto"), [Verb::Click, Verb::Type]);
    assert_eq!(parse("Find price list").cmds, [Cmd { value: Some("price list".into()), ..Cmd::new(Verb::Find) }]);
}

#[test]
fn what_something_is_called_counts_more_than_what_stands_in_a_field() {
    let node =
        |i, r: &str, n: &str, v: &str| Node { k: Kind::Control, i, p: -1, r: r.into(), n: n.into(), v: v.into(), ..Default::default() };
    let nodes = [node(1, "searchbox", "Search", "requests"), node(2, "link", "requests 2.34.2", ""), node(3, "combobox", "Sort", "Price")];
    assert_eq!(seek(&nodes, "requests", None, "").expect("a link").i, 2);
    assert_eq!(seek(&nodes, "Price", None, "").expect("a list").i, 3);
}

/// All controls in short: role, name, (guess), hover, [states]
fn told(s: &Snap, hover: bool) -> Vec<String> {
    let tell = |n: &Node| {
        let or = |t: &str| if t.is_empty() { "-".to_string() } else { t.to_string() };
        let guess = if n.guess.is_empty() { String::new() } else { format!(" ({})", n.guess) };
        let hov = if hover && n.hov > 0 { " hover" } else { "" };
        let states = if n.s.is_empty() { String::new() } else { format!(" [{}]", n.s.join(",")) };
        format!("{} {}{guess}{hov}{states}", n.r, or(&n.n))
    };
    controls(s).map(tell).collect()
}

#[test]
fn what_the_normal_reader_finds_out_by_itself_and_the_plain_one_does_not() {
    let want = [
        "button - (delete)",
        "clickable - (hand swatch)",
        "clickable Blue",
        "button - (home)",
        "button Remove hover",
        "clickable Rename hover",
        "clickable - (delete) hover",
        "button Ghost",
        "checkbox Gift [checked]",
        "checkbox Express [not checked]",
        "clickable - (delete)",
        "button More [closed]",
    ];
    assert_eq!(told(snap("/plain"), true), want);
    let plain = snap("/plain plain");
    let want = [
        "button -",
        "clickable Blue",
        "button home",
        "button -",
        "checkbox Gift [checked]",
        "clickable Express",
        "clickable -",
        "button More",
    ];
    assert_eq!(told(plain, true), want);
    for (name, s) in &site::run(all()).snaps {
        assert!(!json!(s).to_string().contains("Not yet to be read"), "{name}");
    }
    assert!(plain.nodes.iter().all(|n| n.x.is_empty()));
}

#[test]
fn things_to_press_that_nobody_gave_a_name() {
    let want = [
        "clickable - (dark switch)",
        "clickable - (switch) [on]",
        "clickable - (filter color red)",
        "clickable - (save) [selected]",
        "clickable - (icon)",
        "clickable - (remove row)",
        "clickable - (rate 4)",
        "button - (add bag)",
        "clickable M [selected]",
        "clickable Sunday [disabled]",
        "button List [selected]",
        "button Grid [off]",
        "link Here",
    ];
    assert_eq!(told(snap("/mute"), false), want);
    // Without a name in the page the plain reader has none either, and no state that only a class name gives away.
    assert!(snap("/mute plain").nodes.iter().all(|n| n.guess.is_empty() && n.s.is_empty()));
}

#[test]
fn a_card_that_can_be_pressed_and_what_can_be_pressed_in_it() {
    let s = snap("/cards");
    let around = |n: &Node| usize::try_from(n.p).ok().map_or("", |p| s.nodes[p].n.as_str());
    let all: Vec<_> = controls(s).map(|n| [&n.r, if n.n.is_empty() { &n.guess } else { &n.n }, around(n)]).collect();
    let want = [
        ["clickable", "Blue mug new", ""],
        ["clickable", "save", "Blue mug new"],
        ["link", "Green mug", ""],
        ["clickable", "fav", "Green mug"],
    ];
    assert_eq!(all, want);
}

/// Role, name and states in one line
fn short(n: &Node) -> String {
    let words: Vec<_> = [&n.r, &n.n].into_iter().chain(&n.s).map(String::as_str).collect();
    words.join(" ")
}

#[test]
fn a_menu_that_opens_inside_of_its_own_button_and_days_that_are_only_paler() {
    let want = [
        "clickable Colour",
        "clickable Size",
        "clickable Small",
        "clickable Large",
        "button Sort by",
        "clickable Newest",
        "clickable Oldest",
        "link Cart 3",
        "clickable 4 marked as off",
        "clickable 5 taken",
        "clickable 6 selected",
        "clickable 7",
        "clickable Reviews off",
    ];
    assert_eq!(controls(snap("/menus")).map(short).collect::<Vec<_>>(), want);
}

/// The controls below a heading, each with its state
fn under(o: &Outline, title: &str) -> Vec<String> {
    let below = |at: usize| o.info[at].section.is_some_and(|s| o.nodes[s].n == title);
    o.nodes.iter().enumerate().filter(|(at, n)| n.k == Kind::Control && below(*at)).map(|(_, n)| short(n)).collect()
}

#[test]
fn a_list_item_that_gets_pressed_itself_is_a_control_and_still_the_item_of_its_list() {
    let o = outline(snap("/picks"));
    let want =
        ["clickable Newest first", "clickable Lowest price selected", "clickable Best rated", "clickable Shoes", "clickable Paris France"];
    assert_eq!(under(&o, "Sort"), want);
    let want = [
        "clickable Red",
        "clickable Blue",
        "clickable Small",
        "clickable Large",
        "clickable Size",
        "clickable Colour",
        "clickable Green",
        "clickable Grey",
    ];
    assert_eq!(under(&o, "Listener"), want);
    let pressed = o.nodes.iter().zip(&o.info).filter(|(n, _)| n.r == "clickable" && !["Size", "Colour", "Oil"].contains(&n.n.as_str()));
    let items: Vec<_> = pressed.map(|(_, me)| me.item.filter(|i| *i > 0 && o.nodes[*i].r == "item")).collect();
    let own: HashSet<_> = items.iter().flatten().collect();
    assert!(own.len() == items.len(), "every one has an item of its own");
}

#[test]
fn a_list_item_that_is_only_there_to_be_read_stays_as_it_was() {
    let o = outline(snap("/picks"));
    let want = ["link Home", "button Remove", "checkbox Salt not checked", "clickable Oil", "link Start"];
    assert_eq!(under(&o, "Others"), want);
    let texts = texts(snap("/picks"));
    for t in ["Milk", "You are here", "Rain", "Sun"] {
        assert!(texts.contains(&t), "{t}");
    }
}

#[test]
fn a_row_that_gets_pressed_itself_keeps_its_cells() {
    let o = outline(snap("/picks"));
    assert_eq!(under(&o, "Orders"), ["clickable Anna Berg", "clickable Tom Hall", "link Ida Lind"]);
    let text = passages(snap("/picks"), "Which order has the highest sum?", 500.0, "");
    fits(&text, r"Sum: highest \$35 \(Tom Hall\)");
}

#[test]
fn a_list_item_that_was_pressed_is_found_again() {
    site::run(async {
        let page = open(&all().await.site, "/picks").await;
        let snap = page.index().await.expect("a snapshot");
        for name in ["Lowest price", "Blue", "Large", "Tom Hall"] {
            let i = snap.nodes.iter().find(|n| n.n == name).expect("a control").i;
            let mut print = page.call("fingerprint", json!([i])).await.expect("a fingerprint");
            print["kind"] = Value::from("control");
            let print: Print = serde_json::from_value(print).expect("a fingerprint");
            assert_eq!(print.name, name);
            assert_eq!(spot(&print, &snap, &Inputs::new(), 0).map(|n| n.i), Some(i), "{name}");
        }
        page.close().await;
    });
}

#[test]
fn a_page_that_asks_for_fonts_and_animations_keeps_going() {
    fits(&json!(snap("/fonts").nodes).to_string(), "Ready 0");
}

#[test]
fn reads_the_text_that_style_sheets_draw() {
    let want = ["× List", "New: Coat", "Bag (3)", "", "Off", "Paper", "Star", "Step", "Var Name", "Strong One", "Weak Two", "* Must"];
    // Icons have no name for a plain reader. It gets the sign from the icon font, which says nothing.
    assert_eq!(names(snap("/drawn plain")), want);
    let said = |all: &[&'static str]| all.iter().copied().filter(|n| !n.is_empty()).collect::<Vec<_>>();
    assert_eq!(said(&names(snap("/drawn"))), said(&want));
    fits(&texts(snap("/drawn")).join(" "), "Home ?/ ?Shop ?Wool");
}

#[test]
fn a_tick_a_cross_or_a_dash_alone_in_a_cell_is_an_answer() {
    let want =
        ["Plan", "Logs", "Login", "Backup", "Seats", "Basic", "✗", "✓", "image: cross", "—", "Pro", "✓", "✗", "image: check", "?", "★★★★☆"];
    assert_eq!(texts(snap("/ticks")), want);
}

#[test]
fn style_sheets_that_import_others_and_content_that_is_folded_away() {
    assert_eq!(texts(snap("/imports")), ["Fourth"]);
    assert_eq!(texts(snap("/folded")), ["Open"]);
}

#[test]
fn labels_stand_apart_letters_stay_together() {
    let s = snap("/seams");
    let all = [names(s), texts(s)].concat();
    assert_eq!(all, ["Pope Leo Talks go on", "See the list of parts, then order.", "Hey"]);
}
