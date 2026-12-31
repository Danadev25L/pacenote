//! Where an answer stood, on pages that a browser has really read: Lightpanda, or Chrome with `TEST_BROWSER=chrome`.
mod site;

use pacenote::Snap;
use pacenote::engine::Open;
use pacenote::outline::{lines, outline};
use pacenote::place::{Asked, Reread, Spot, remember, reread, shows};
use pacenote::trail::Inputs;
use serde_json::json;

/// What the browser sees on a page with this in it
fn look(body: &str) -> Snap {
    site::run(async {
        let site = site::Site::start().await;
        site.add("/page", site::HTML, format!("<!doctype html><title>x</title><body>{body}</body>"));
        let page = site::browser().await.new_page(Open::default()).await.expect("a page");
        page.goto(&format!("{}/page", site.url)).await.expect("the page");
        let snap = page.index().await.expect("a snapshot");
        page.close().await;
        snap
    })
}

fn with(name: &str, value: &str) -> Inputs {
    [(name.to_string(), value.to_string())].into()
}

/// Reads again what was remembered.
fn again(at: &Spot, goal: &str, inputs: &Inputs, body: &str) -> Reread {
    reread(&look(body), at, goal, inputs)
}

/// A question, and what one page has taught about it
struct Learned {
    goal: String,
    at: Option<Spot>,
}

impl Learned {
    /// The answer on another page, or nothing if the AI has to look again
    fn read(&self, body: &str) -> Option<String> {
        self.read_for(&self.goal, &Inputs::new(), body)
    }

    fn read_for(&self, goal: &str, inputs: &Inputs, body: &str) -> Option<String> {
        let r = again(self.at.as_ref()?, goal, inputs, body);
        r.sure.then_some(r.answer)
    }
}

fn learn(goal: &str, answer: &str, body: &str) -> Learned {
    learn_for(goal, &Inputs::new(), answer, body)
}

fn learn_for(goal: &str, inputs: &Inputs, answer: &str, body: &str) -> Learned {
    let at = remember(&look(body), answer, Asked { goal, inputs: Some(inputs), ..Asked::default() });
    Learned { goal: goal.into(), at }
}

fn some(answer: &str) -> Option<String> {
    Some(answer.into())
}

fn facts(price: &str, stock: u32, more: &str) -> String {
    format!(
        "<h1>Blue mug</h1><p>A mug for every day.</p><dl><dt>Price</dt><dd>{price}</dd><dt>In stock</dt><dd>{stock}</dd>{more}</dl><p>Ships from Porto.</p>"
    )
}

#[test]
fn reads_the_value_of_today_next_to_the_same_label() {
    let mug = learn("How much is the blue mug?", "£12.50", &facts("£12.50", 7, ""));
    assert!(mug.at.is_some());
    assert_eq!(mug.read(&facts("£14.00", 3, "")), some("£14.00"));
    let more = format!("<div>Sale until Sunday!</div>{}", facts("£9.99", 3, "<dt>Colour</dt><dd>blue</dd>"));
    assert_eq!(mug.read(&more), some("£9.99"), "other things around it do no harm");
}

#[test]
fn asks_the_ai_again_when_the_place_is_gone_empty_or_not_the_only_one() {
    let mug = learn("How much is the blue mug?", "£12.50", &facts("£12.50", 7, ""));
    assert_eq!(mug.read("<h1>Blue mug</h1><p>No longer available.</p>"), None, "the label is gone");
    assert_eq!(mug.read(&facts("Loading…", 7, "")), None, "the page is not ready");
    assert_eq!(mug.read(&facts("n/a", 7, "")), None);
    assert_eq!(mug.read(&facts("£14.00", 7, "<dt>Price</dt><dd>£11.00</dd>")), None, "two prices: which one is meant?");
    assert_eq!(mug.read(&facts("£14.00 £11.00", 7, "")), None, "an old and a new price");
    assert_eq!(mug.read(&facts("14 days", 7, "")), None, "that is not a price");
}

#[test]
fn all_places_that_are_still_there_must_say_the_same() {
    let both = |a: &str, b: &str| {
        format!(
            "<h1>Tool</h1><table><tr><th>Latest version</th><td>{a}</td></tr><tr><th>Licence</th><td>MIT</td></tr></table><p>Install version {b} with one command.</p>"
        )
    };
    let tool = learn("What is the latest version of the tool?", "2.4.1", &both("2.4.1", "2.4.1"));
    assert_eq!(tool.at.as_ref().expect("a place").facts[0].places.len(), 2);
    assert_eq!(tool.read(&both("2.5.0", "2.5.0")), some("2.5.0"));
    assert_eq!(tool.read(&both("2.5.0", "2.4.1")), None);
}

fn city(name: &str, land: &str, people: &str, mayor: &str) -> String {
    format!(
        r##"<h1>{name}</h1><p>{name} is a city.</p><table><tr><th>Country</th><td>{land}</td></tr><tr><th>Population</th><td>{people}</td></tr><tr><th>Mayor</th><td><a href="#m">{mayor}</a> <a href="#1">[4]</a></td></tr></table>"##
    )
}

fn lisbon() -> String {
    city("Lisbon", "Portugal", "545,796", "Ana Reis")
}

#[test]
fn the_same_question_for_another_input() {
    let answer = "Lisbon has a population of 545,796.";
    let learned = learn_for("What is the population of Lisbon?", &with("city", "Lisbon"), answer, &lisbon());
    assert_eq!(learned.at.as_ref().expect("a place").say, "{city} has a population of {1}.");
    assert!(shows(learned.at.as_ref(), "city"), "the page names the input, so it cannot be about something else unnoticed");
    let oslo = city("Oslo", "Norway", "717,710", "Per Dahl");
    let read = learned.read_for("What is the population of Oslo?", &with("city", "Oslo"), &oslo);
    assert_eq!(read, some("Oslo has a population of 717,710."));
}

#[test]
fn names_are_read_whole_without_footnotes_across_links() {
    let mayor = learn_for("Who is the mayor of Lisbon?", &with("city", "Lisbon"), "Ana Reis", &lisbon());
    let oslo = city("Oslo", "Norway", "717,710", "Kari van der Berg");
    assert_eq!(mayor.read_for("Who is the mayor of Oslo?", &with("city", "Oslo"), &oslo), some("Kari van der Berg"));
    let licence = |l: &str| format!("<h1>Tool</h1><p>Licence: {l}</p><p>Size: 3 MB</p>");
    let two = learn("Which licence does the tool have?", "MIT", &licence(r#"<a href="/m">MIT</a>"#));
    assert_eq!(two.read(&licence(r#"<a href="/m">MIT</a> OR <a href="/a">Apache-2.0</a>"#)), some("MIT OR Apache-2.0"));
}

#[test]
fn never_remembers_what_is_a_new_question_every_day() {
    let mug = |(name, price)| format!("<li><h3>{name} mug</h3><span>£{price}.00</span></li>");
    let list = format!("<h1>Mugs</h1><ul>{}</ul>", [("Red", 8), ("Blue", 6), ("Green", 9)].map(mug).concat());
    for (goal, answer) in [
        ("What is the cheapest mug?", "Blue mug"),
        ("Which is the first mug in the list?", "Red mug"),
        ("Which colours are there?", "Red, Blue and Green"),
        ("Which mug should I take, the red or the blue one?", "Blue"),
        ("Is the shop open?", "Yes, probably"),
    ] {
        assert_eq!(learn(goal, answer, &list).at, None, "{goal}");
    }
}

#[test]
fn a_place_that_has_nothing_to_do_with_the_question_is_tried_out_first() {
    let body = |who: &str| format!("<h1>Lamp</h1><p>A lamp by {who}</p><p>Made of steel</p>");
    let goal = "Whose work is this?";
    let first = learn(goal, "Ida Holm", &body("Ida Holm"));
    assert!(first.at.is_some());
    assert_eq!(first.read(&body("Jon Rask")), None, "on trial");
    let asked = Asked { goal, old: first.at.as_ref(), ..Asked::default() };
    let second = Learned { goal: goal.into(), at: remember(&look(&body("Jon Rask")), "Jon Rask", asked) };
    assert_eq!(second.read(&body("Mia Lund")), some("Mia Lund"), "the AI and the place said the same new thing");
}

#[test]
fn two_pages_teach_what_may_differ() {
    let body = |name: &str, version: &str, text: &str| format!("<h1>{name} {version}</h1><p>{text}</p><p>Install it today.</p>");
    let goal = |name: &str| format!("Which version of {name} is out?");
    let learn = |name: &str, version: &str, text: &str, old: Option<&Spot>| {
        let asked = Asked { goal: &goal(name), inputs: Some(&with("name", name)), old, ..Asked::default() };
        remember(&look(&body(name, version, text)), version, asked)
    };
    let a = learn("requests", "2.34.2", "HTTP for humans", None);
    let b = learn("flask", "3.1.2", "A small framework", a.as_ref()).expect("a place");
    let r = again(&b, &goal("rich"), &with("name", "rich"), &body("rich", "14.0.0", "Colours in the terminal"));
    assert_eq!((r.sure, r.answer.as_str()), (true, "14.0.0"));
}

#[test]
fn fills_in_a_form_without_an_ai() {
    let ask = |city: &str| format!("Country and population of {city}");
    let data = json!({ "city": "Lisbon", "population": 545796, "more": { "country": "Portugal" } });
    let learn = |answer: &str| {
        let asked = Asked { goal: &ask("Lisbon"), inputs: Some(&with("city", "Lisbon")), data: Some(&data), tag: "a", old: None };
        remember(&look(&lisbon()), answer, asked)
    };
    // Two values in a row could be a list, so the sentence is not kept. With labels it is.
    assert_eq!(learn("Portugal, 545,796"), None);
    let told = learn("Country: Portugal. Population: 545,796.").expect("a place");
    let r = again(&told, &ask("Oslo"), &with("city", "Oslo"), &city("Oslo", "Norway", "717,710", "Per Dahl"));
    assert!(r.sure);
    assert_eq!(r.data, Some(json!({ "city": "Oslo", "population": 717710, "more": { "country": "Norway" } })));
}

#[test]
fn dates_times_ago_and_numbers_with_spaces() {
    let body = |day: &str, ago: &str, n: &str| format!("<h1>Tool</h1><p>Released: {day} ({ago})</p><p>Downloads: {n}</p>");
    let (first, later) = (body("May 14, 2026", "3 days ago", "1 234 567"), body("Jun 2, 2026", "yesterday", "1 240 001"));
    assert_eq!(learn("When was the tool released?", "May 14, 2026", &first).read(&later), some("Jun 2, 2026"));
    assert_eq!(learn("How many downloads does the tool have?", "1 234 567", &first).read(&later), some("1 240 001"));
}

#[test]
fn one_line_is_one_line_whatever_it_is_made_of() {
    let snap = look(
        r##"<h1>Tool</h1><p>By <a href="/a">Ana</a>, <b>Ben</b> and <a href="/c">Cem</a> (in <a href="/p">Porto</a>).<sup><a href="#1">[1]</a></sup></p><div><span>Licence</span><span>MIT</span></div><div style="display:flex"><div>left</div><div>right</div></div>"##,
    );
    let o = outline(&snap);
    let texts: Vec<String> = lines(&o).into_iter().map(|l| l.text).collect();
    assert_eq!(texts, ["Tool", "By Ana, Ben and Cem (in Porto).", "LicenceMIT", "left", "right"]);
}
