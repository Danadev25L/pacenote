//! The notes for an AI, made from pages that a browser has really read: Lightpanda, or Chrome with `TEST_BROWSER=chrome`.
mod site;

use pacenote::engine::Open;
use pacenote::notes::{Notes, notes};
use pacenote::rank::Ask;
use pacenote::{Snap, js};

const GOODS: [(&str, u32); 4] = [("Green tea", 4), ("Blue cup", 9), ("Tea pot", 25), ("Black tea", 6)];

/// Cards whose picture and whose title are both links
fn cards() -> String {
    let card = |(name, price)| {
        format!(
            r#"<li><a href="/x"><img src="x.png" alt="{name} photo"></a><h3><a href="/{price}">{name}</a></h3><span>${price}.00</span><form action="/add"><button>Add to cart</button></form></li>"#
        )
    };
    format!("<h1>All products</h1><p>Free delivery today.</p><ul>{}</ul>", GOODS.map(card).concat())
}

/// A list that is far too long for the notes
fn many() -> String {
    let mug = |i| {
        format!(
            "<li><h3>Mug number {i}</h3><p>A mug for coffee, tea and other warm drinks, made by hand.</p><span>${i}.00</span><button>Add mug {i} to cart</button></li>"
        )
    };
    format!("<h1>All products</h1><p>Free delivery today.</p><ul>{}</ul>", (0..80).map(mug).collect::<String>())
}

/// Rows whose title is a button, and there is a second button with the same name on the picture
fn twice() -> String {
    let long = "A very long text about what it is, how it was made, who made it and why one would want to have it at home, that nobody ever reads.";
    let row = |(name, price)| {
        format!(
            r#"<div class="item"><button aria-label="Details of {name}"><img src="x.png"></button><button aria-label="Details of {name}">{name}</button><p>{long}</p><b>${price}.00</b><button>Add to cart</button></div>"#
        )
    };
    let rest = "<p>Paragraph about gardens, bridges and old trains, so that the page gets long.</p>".repeat(200);
    format!("<h1>Shop</h1><div>{}</div>{rest}", GOODS.map(row).concat())
}

/// What the browser sees on a page with this in it
fn read(body: &str) -> Snap {
    site::run(async {
        let site = site::Site::start().await;
        site.add("/page", site::HTML, format!("<!doctype html><title>Page</title>{body}"));
        let page = site::browser().await.new_page(Open::default()).await.expect("a page");
        page.goto(&format!("{}/page", site.url)).await.expect("the page");
        let snap = page.index().await.expect("a snapshot");
        page.close().await;
        snap
    })
}

fn short(body: &str, goal: &str, budget: f64) -> Notes {
    notes(&read(body), &Ask { goal, budget: Some(budget), ..Ask::default() })
}

#[track_caller]
fn fits(text: &str, pattern: &str) {
    assert!(js::re(pattern, "").is_match(text), "{pattern} is not in:\n{text}");
}

#[test]
fn a_small_page_is_shown_whole_in_reading_order() {
    let v = notes(&read(&cards()), &Ask::default());
    assert!(v.whole);
    fits(
        &v.text,
        r"^# All products\nFree delivery today\.\n- \[\d+\] Green tea photo\n# Green tea\n- \[\d+\] Green tea · \$4\.00\nform: \[\d+\] button Add to cart\n- ",
    );
}

#[test]
fn a_row_named_in_the_task_is_shown_however_far_down_it_is() {
    let v = short(&many(), "Put mug number 41 in the cart", 500.0);
    assert!(!v.whole && v.tokens < 620, "{} tokens", v.tokens);
    fits(&v.text, r"# Mug number 41\n- \$41\.00 · \[\d+\] button Add mug 41 to cart");
    fits(&v.text, r"… \+\d+ rows");
}

#[test]
fn a_row_whose_title_is_a_button_keeps_its_title() {
    let v = short(&twice(), "Put the blue cup in the cart", 300.0);
    fits(&v.text, r"Details of Blue cup.*\$9\.00.*button Add to cart");
}

#[test]
fn a_bar_with_the_menu_and_a_lone_button_are_no_popups_a_cookie_box_is_one() {
    let text = notes(&read(include_str!("notes/bar.html")), &Ask::default()).text;
    assert_eq!(text.matches("POPUP").count(), 1, "{text}");
    fits(&text, r"POPUP: We use cookies\. · \[\d+\] button Accept");
    fits(&text, r"\[\d+\] button Chat");
}
