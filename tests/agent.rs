//! The agent does whole tasks on the small website of `site.rs`, with an AI that follows a script.
//! What the memory does without a browser is tested in `src/trail.rs`.

mod fake;
mod site;

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use fake::{Actor, has};
use futures_util::future::BoxFuture;
use pacenote::agent::{Finished, Memory, Options, Strong, run};
use pacenote::ai::{Ai, Answer, Question};
use pacenote::engine::{Browser, Engine, Open, Page};
use pacenote::guard::{AskPerson, Secret};
use pacenote::notes::Notes;
use pacenote::session::{Event, On, Session};
use pacenote::trail::{Route, Trails};
use pacenote::{Error, Result, Verb};
use serde_json::json;
use site::Site;
use tokio_util::sync::CancellationToken;

/// A website and a folder for the memory, new for every test
struct Stage {
    site: Site,
    browser: Browser,
    dir: PathBuf,
}

impl Stage {
    async fn new() -> Stage {
        static N: AtomicUsize = AtomicUsize::new(0);
        let name = format!("pacenote-agent-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
        Stage { site: Site::start().await, browser: site::browser().await, dir: std::env::temp_dir().join(name) }
    }

    /// The memory, read anew from its folder
    fn trails(&self) -> Trails {
        Trails::new(&self.dir)
    }

    async fn try_go(&self, goal: &str, path: &str, ai: Arc<dyn Ai>, mut o: Options) -> Result<Finished> {
        if matches!(o.strong, Strong::Usual) {
            o.strong = Strong::Off;
        }
        // never the memory of the person who runs the tests
        if matches!(o.trails, Memory::Usual) {
            o.trails = Memory::Off;
        }
        let start = format!("{}{path}", self.site.url);
        run(goal, Options { browser: Some(self.browser.clone()), start, ai: Some(ai), ..o }).await
    }

    async fn go(&self, goal: &str, path: &str, ai: &Arc<Actor>, o: Options) -> Finished {
        self.try_go(goal, path, ai.clone(), o).await.expect("a result")
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn with(trails: &Trails) -> Options {
    Options { trails: Memory::Given(trails.clone()), ..Default::default() }
}

fn plain() -> Options {
    Options::default()
}

/// An AI that must not be asked for a step
fn nobody() -> Arc<Actor> {
    Actor::new(&[]).arc()
}

fn route(r: &Finished) -> &Route {
    r.route.as_ref().unwrap_or_else(|| panic!("nothing was learned. {}", r.why))
}

/// Which steps were learned, and before which of them it has to wait
fn waits(r: &Finished) -> Vec<(Verb, bool)> {
    route(r).steps.iter().map(|s| (s.verb, s.slow)).collect()
}

#[test]
fn detours_are_not_remembered() {
    site::run(async {
        let s = Stage::new().await;
        let trails = s.trails();
        let open = format!("open {}/product/123", s.site.url);
        let ai = Actor::new(&["click <Zoo>", &open, "done £10.00"]).inputs(&[("product", "123")]).answers().arc();
        let a = s.go("What does product 123 cost?", "/", &ai, with(&trails)).await;
        assert_eq!(a.answer, "£10.00", "{}", a.why);
        let steps: Vec<_> = route(&a).steps.iter().map(|x| (x.verb, x.value.clone().unwrap_or_default())).collect();
        assert_eq!(steps, [(Verb::Open, format!("{}/product/{{product:url}}", s.site.url))]);
        let b = s.go("What does product 456 cost?", "/", &nobody(), with(&trails)).await;
        assert_eq!((b.answer.as_str(), b.spent.calls, b.known), ("£99.00", 0, true), "{}", b.why);
    });
}

#[test]
fn waits_where_it_had_to_wait_before_and_finds_the_same_kind_of_link_for_another_name() {
    site::run(async {
        let s = Stage::new().await;
        let trails = s.trails();
        let lines = ["type <Search packages> requests +enter", "wait 3", "click <requests 2026>", "done 2.34.2"];
        let ai = Actor::new(&lines).inputs(&[("package", "requests")]).answers().arc();
        let a = s.go("What is the newest version of requests?", "/packages", &ai, with(&trails)).await;
        assert_eq!(a.answer, "2.34.2", "{}", a.why);
        assert_eq!(waits(&a), [(Verb::Type, false), (Verb::Click, true)]);
        let b = s.go("What is the newest version of flask?", "/packages", &nobody(), with(&trails)).await;
        assert_eq!((b.answer.as_str(), b.spent.calls, b.known), ("3.1.3", 0, true), "{}", b.why);
    });
}

#[test]
fn a_healed_way_still_waits_where_it_had_to_wait_before() {
    site::run(async {
        let s = Stage::new().await;
        let trails = s.trails();
        s.site.now().check = 500;
        s.site.now().gone = "/package/Flask".into();
        let lines = ["type <Search packages> requests +enter", "wait 1", "click <requests 2026>", "done"];
        let a = s
            .go("Open the page of requests", "/packages", &Actor::new(&lines).inputs(&[("package", "requests")]).arc(), with(&trails))
            .await;
        assert_eq!(waits(&a), [(Verb::Type, false), (Verb::Click, true)]);
        // The known link leads to an error page now, so the AI does this step. The error is no part of the new way.
        let ai = Actor::new(&["click <Flask Admin>", "done"]).inputs(&[("package", "flask")]).arc();
        let b = s.go("Open the page of flask", "/packages", &ai, with(&trails)).await;
        assert!(b.ok, "{}", b.why);
        assert_eq!(waits(&b), [(Verb::Type, false), (Verb::Click, true)]);
    });
}

/// How long the way waits for something on a page that shows it late. Real pages, all at the same time, because the time itself is the test.
#[test]
#[ignore = "takes half a minute"]
fn waits_long_for_a_page_that_is_still_busy_and_not_for_one_that_has_settled_on_something_else() {
    const TEXT: &str = "<p>One moment, please.</p>";
    const OTHER: &str = "<a href=/form>Sign in</a>";
    /// Walks a way of one step on a page that shows only `first`, and the link after `ms`. Returns how it ended, and after how many seconds.
    async fn walk(s: &Stage, nr: usize, first: &str, ms: Option<u64>, slow: bool, open: bool) -> (&'static str, u64) {
        let later = ms.map_or(String::new(), |ms| format!("setTimeout(() => {{ m.innerHTML = '<a href=/zoo>Results</a>' }}, {ms});"));
        let request = if open { "fetch('/silent');" } else { "" };
        let path = format!("/slow{nr}");
        // The wait before the link is learned on a page that shows it after one second.
        let page = |script: &str| {
            format!("<title>Slow</title><main id=m>{first}</main><script>const m = document.getElementById('m');{script}</script>")
        };
        let learn = "setTimeout(() => { m.innerHTML = '<a href=/zoo>Results</a>' }, 1000);";
        let ready = "m.innerHTML = '<a href=/zoo>Results</a>';";
        s.site.add(&path, site::HTML, page(if slow { learn } else { ready }));
        let trails = Trails::new(&s.dir.join(nr.to_string()));
        let lines: &[&str] = if slow { &["wait 2", "click <Results>", "done"] } else { &["click <Results>", "done"] };
        let a = s.go("Open the results", &path, &Actor::new(lines).arc(), with(&trails)).await;
        assert_eq!(waits(&a), [(Verb::Click, slow)], "{}", a.why);
        s.site.add(&path, site::HTML, page(&format!("{request}{later}")));
        // The time counts from the moment the page is there until the link is used or the AI is asked.
        let (t0, seconds) = (Arc::new(OnceLock::new()), Arc::new(OnceLock::new()));
        let begin = t0.clone();
        let on: On = Arc::new(move |e| {
            if matches!(e, Event::Open { .. }) {
                begin.get_or_init(Instant::now);
            }
        });
        let (begin, end) = (t0.clone(), seconds.clone());
        let ai = Actor::new(&[]).look(move |_| {
            end.get_or_init(|| begin.get().expect("the page was opened").elapsed().as_secs());
            "fail gone".into()
        });
        let b = s.go("Open the results", &path, &ai.arc(), Options { on: Some(on), ..with(&trails) }).await;
        let whole = t0.get().expect("the page was opened").elapsed().as_secs();
        (if b.ok { "found" } else { "lost" }, seconds.get().copied().unwrap_or(whole))
    }
    site::run(async {
        let s = &Stage::new().await;
        let all = futures_util::future::join_all([
            walk(s, 1, TEXT, Some(1000), true, false),
            walk(s, 2, TEXT, Some(20000), true, false),
            walk(s, 3, TEXT, None, true, false),
            walk(s, 4, OTHER, None, true, false),
            walk(s, 5, OTHER, Some(14000), true, true),
            walk(s, 6, OTHER, None, true, true),
            walk(s, 7, TEXT, Some(20000), false, false),
        ])
        .await;
        let wanted = [
            ("found", 1, "goes on as soon as it is there"),
            ("found", 20, "a page with nothing to use may still be checking its visitor"),
            ("lost", 30, "but nobody waits for ever"),
            ("lost", 8, "a page with something else to use will not change any more"),
            ("found", 14, "unless a request is still open"),
            ("lost", 15, "but not for ever"),
            ("lost", 0, "nobody had to wait here before"),
        ];
        for ((how, seconds), (want, after, why)) in all.into_iter().zip(wanted) {
            assert!(how == want && (after..=after + 3).contains(&seconds), "{why}: {how} after {seconds} s, not {want} after {after} s");
        }
    });
}

#[test]
fn does_a_task_learns_the_way_and_does_it_again_with_other_values_without_the_ai() {
    site::run(async {
        let s = Stage::new().await;
        let lines = [
            "click <Form>\nnext: name field",
            "type <Name> Ana Silva\nselect <Guests> 3 guests\ntype <Day> 06/14/2027\nclick <Book now>",
            "done Booked",
        ];
        let first = Actor::new(&lines).inputs(&[("name", "Ana Silva"), ("guests", "3 guests"), ("day", "June 14 2027")]).arc();
        let a = s.go("Book a table for Ana Silva, 3 guests, on June 14 2027", "/", &first, with(&s.trails())).await;
        assert!(a.ok, "{}", a.why);
        has(&a.url, r"who=Ana\+Silva.*guests=3\+guests.*day=2027-06-14");
        assert_eq!(route(&a).goal, "Book a table for {name}, {guests}, on {day}");

        let second = nobody();
        let b = s.go("Book a table for Bo Li, 2 guests, on July 1, 2027", "/", &second, with(&s.trails())).await;
        assert!(b.ok, "{}", b.why);
        assert_eq!(second.asked(), 0, "the second time needs no AI at all");
        assert_eq!(b.spent.calls, 0);
        has(&b.url, r"who=Bo\+Li.*guests=2\+guests.*day=2027-07-01");
    });
}

#[test]
fn finds_the_right_row_whatever_its_place_and_closes_banners_only_if_they_are_there() {
    site::run(async {
        let s = Stage::new().await;
        let trails = s.trails();
        let first = Actor::new(&["click <Accept>", "click <Green tea/Add to cart>", "done"]).inputs(&[("item", "green tea")]).arc();
        assert!(s.go("Add green tea to the cart", "/shop", &first, with(&trails)).await.ok);
        assert_eq!(s.site.cart(), ["tea"]);
        let b = s.go("Add tea pot to the cart.", "/shop", &nobody(), with(&trails)).await;
        assert!(b.ok, "{}", b.why);
        assert_eq!(s.site.cart(), ["tea", "pot"]);
        // Something that is not on sale: the AI is asked instead of taking a wrong one.
        let third = Actor::new(&["fail there is no red cup"]).arc();
        assert!(!s.go("Add red cup to the cart", "/shop", &third, with(&trails)).await.ok);
        assert_eq!(s.site.cart(), ["tea", "pot"]);
    });
}

#[test]
fn a_choice_of_the_day_is_made_anew_every_time() {
    site::run(async {
        let s = Stage::new().await;
        let trails = s.trails();
        let first = Actor::new(&["click <Green tea/Add to cart>", "done"]).arc();
        s.go("Add the cheapest tea to the cart", "/room", &first, with(&trails)).await;
        s.site.now().goods = vec![("pot", "Tea pot", 25), ("tea", "Green tea", 14), ("tin", "Black tea", 6)];
        let second = Actor::new(&["click <Black tea/Add to cart>", "done"]).arc();
        let b = s.go("Add the cheapest tea to the cart", "/room", &second, with(&trails)).await;
        assert!(b.ok, "{}", b.why);
        assert!(b.known);
        has(&second.seen(0), r#"Back then the next step was: clicked "Add to cart".*choice for that day"#);
        let mut did = b.trace.steps.iter().flat_map(|x| &x.did);
        assert!(did.any(|d| d.say.contains(r#"clicked "Add to cart" of "Black tea, $6.00""#)), "the history says which one");
        assert_eq!(s.site.cart(), ["tea", "tin"]);
    });
}

#[test]
fn heals_a_route_when_the_website_has_changed() {
    site::run(async {
        let s = Stage::new().await;
        let trails = s.trails();
        let first = Actor::new(&["click <Black tea/Add to cart>", "done"]).inputs(&[("item", "black tea")]).arc();
        s.go("Put black tea in the cart", "/room", &first, with(&trails)).await;
        s.site.now().add = "Into the basket";
        let second = Actor::new(&["click <Tea pot/Into the basket>", "done"]).arc();
        let b = s.go("Put tea pot in the cart", "/room", &second, with(&trails)).await;
        assert!(b.ok, "{}", b.why);
        has(&second.seen(0), "That did not work now");
        let third = nobody();
        let c = s.go("Put green tea in the cart", "/room", &third, with(&trails)).await;
        assert!(c.ok, "{}", c.why);
        assert_eq!(third.asked(), 0, "the healed route works without the AI");
        assert_eq!(s.site.cart(), ["tin", "pot", "tea"]);
    });
}

#[test]
fn the_same_task_in_other_words() {
    site::run(async {
        let s = Stage::new().await;
        let trails = s.trails();
        let first = Actor::new(&["click <Green tea/Add to cart>", "done"]).inputs(&[("item", "green tea")]).arc();
        s.go("Add green tea to the cart", "/room", &first, with(&trails)).await;
        let second = Actor::new(&[]).route(json!({ "route": 1, "inputs": [{ "name": "item", "value": "black tea" }] })).arc();
        let b = s.go("Please put black tea into my cart", "/room", &second, with(&trails)).await;
        assert!(b.ok, "{}", b.why);
        assert_eq!(second.asked(), 0);
        assert_eq!(s.site.cart(), ["tea", "tin"]);
    });
}

#[test]
fn answers_questions_again_from_the_page_of_today() {
    site::run(async {
        let s = Stage::new().await;
        let trails = s.trails();
        let lines = ["find refund desk", "read When is the refund desk open?", "done from 10 to 12 on Tuesdays"];
        let first = Actor::new(&lines).answers().arc();
        let o = Options { schema: Some(json!({ "type": "object" })), ..with(&trails) };
        let a = s.go("When is the refund desk open?", "/big", &first, o).await;
        assert!(a.ok, "{}", a.why);
        assert!(first.seen(1).contains("refund desk is open"), "find brings it into the notes");
        has(&first.seen(2), "this page says:\n\"\"\"\n# Help\nThe refund desk is open from 10 to 12 on Tuesdays");
        assert_eq!(a.data, Some(json!({ "hours": "10 to 12" })));
        let b = s.go("When is the refund desk open?", "/big", &nobody(), with(&trails)).await;
        assert_eq!(b.answer, "from 10 to 12 on Tuesdays", "{}", b.why);
        assert_eq!(b.spent.calls, 0, "the second time the answer is read where it stood");
        assert_eq!(b.url, format!("{}/big", s.site.url));
        assert!(first.seen(0).len() < 9000, "a big page stays small");
    });
}

#[test]
fn the_same_question_on_another_page_is_answered_from_that_page() {
    site::run(async {
        let s = Stage::new().await;
        let trails = s.trails();
        const GOAL: &str = "What does it cost?";
        let a = s.go(GOAL, "/product/123", &Actor::new(&["done £10.00"]).answers().arc(), with(&trails)).await;
        assert_eq!(a.answer, "£10.00");
        let b = s.go(GOAL, "/product/456", &nobody(), with(&trails)).await;
        assert_eq!((b.answer.as_str(), b.spent.calls), ("£99.00", 0), "{}", b.why);
        // From the start page nobody knows which product is meant. The old address must not be the answer.
        let ai = Actor::new(&["fail which product?"]).arc();
        let c = s.go(GOAL, "/", &ai, with(&trails)).await;
        assert_eq!((c.ok, c.known), (false, false));
        has(&ai.seen(0), "PAGE: Start");
    });
}

#[test]
fn a_value_in_an_address_is_an_input_like_any_other() {
    site::run(async {
        let s = Stage::new().await;
        let trails = s.trails();
        let first = Actor::new(&["done £25.00"]).answers().inputs(&[("item", "pot")]).arc();
        let a = s.go("What does the pot cost?", "/product/pot", &first, with(&trails)).await;
        assert_eq!(route(&a).start, "/product/{item:url}");
        for from in ["/product/cup", "/"] {
            let b = s.go("What does the cup cost?", from, &nobody(), with(&trails)).await;
            assert_eq!((b.answer.as_str(), b.spent.calls), ("£9.00", 0), "from {from}: {}", b.why);
        }
        // There is no page for this one, so the known way is no help.
        let ai = Actor::new(&["fail no such thing"]).arc();
        assert!(!s.go("What does the rocket cost?", "/", &ai, with(&trails)).await.ok);
        has(&ai.seen(0), "PAGE: Start");
    });
}

#[test]
fn an_address_that_the_task_does_not_explain_is_not_opened_for_other_values() {
    site::run(async {
        let s = Stage::new().await;
        let trails = s.trails();
        let price = |what: &'static str, ai: Arc<Actor>| {
            let (s, o) = (&s, with(&trails));
            async move { s.go(&format!("What does the {what} cost?"), "/", &ai, o).await }
        };
        price("red bowl", Actor::new(&["open /product/123", "done £10.00"]).answers().inputs(&[("item", "red bowl")]).arc()).await;
        assert_eq!(price("red bowl", nobody()).await.answer, "£10.00", "the same thing is at the same address");
        let ai = Actor::new(&["open /product/456", "done £99.00"]).arc();
        assert_eq!(price("blue bowl", ai.clone()).await.answer, "£99.00");
        has(&ai.seen(0), r"A similar task was done here before.*opened /product/123");

        // Here a step shows the value, so the way is known. Only the address in it is not.
        let note = |what: &'static str, ai: Arc<Actor>| {
            let (s, o) = (&s, with(&trails));
            async move { s.go(&format!("Note down the {what} and tell me its price"), "/todo", &ai, o).await }
        };
        let lines = ["type <New task> red bowl +enter\nopen /product/123", "done £10.00"];
        note("red bowl", Actor::new(&lines).answers().inputs(&[("item", "red bowl")]).arc()).await;
        let other = Actor::new(&["open /product/456"]).arc();
        let b = note("blue bowl", other.clone()).await;
        has(&other.seen(0), r#"typed "blue bowl"(?s:.*)the next step was: opened /product/123.*That was a choice for that day"#);
        assert_eq!(b.answer, "£99.00", "{}", b.why);
    });
}

#[test]
fn an_error_page_is_not_where_the_way_leads() {
    site::run(async {
        let s = Stage::new().await;
        let trails = s.trails();
        let first = Actor::new(&["open /product/bowl", "done"]).inputs(&[("item", "bowl")]).arc();
        s.go("Open the page of the bowl", "/", &first, with(&trails)).await;
        let b = s.go("Open the page of the cup", "/", &nobody(), with(&trails)).await;
        has(&b.url, "product/cup$");
        let ai = Actor::new(&["fail there is no spoon"]).arc();
        assert!(!s.go("Open the page of the spoon", "/", &ai, with(&trails)).await.ok);
        assert!(ai.seen(0).contains("PAGE: Start"), "it went back before asking");
        has(&ai.seen(0), "That did not work now");
    });
}

#[test]
fn three_texts_sent_from_one_field_are_three_steps() {
    site::run(async {
        let s = Stage::new().await;
        let trails = s.trails();
        s.site.now().todo.clear();
        let lines = ["buy milk", "call Ana", "water the plants"].map(|x| format!("type <New task> {x} +enter")).join("\n");
        let first = Actor::new(&[&lines, "done"]).inputs(&[("a", "buy milk"), ("b", "call Ana"), ("c", "water the plants")]).arc();
        let a = s.go("Add these tasks: buy milk, call Ana, water the plants", "/todo", &first, with(&trails)).await;
        assert_eq!(route(&a).steps.len(), 3);
        let b = s.go("Add these tasks: pay rent, fix bike, read", "/todo", &nobody(), with(&trails)).await;
        assert!(b.ok, "{}", b.why);
        assert_eq!(s.site.now().todo, ["buy milk", "call Ana", "water the plants", "pay rent", "fix bike", "read"]);
    });
}

#[test]
fn a_tick_box_is_not_clicked_twice() {
    site::run(async {
        let s = Stage::new().await;
        let trails = s.trails();
        s.go("Switch the newsletter on", "/set", &Actor::new(&["click <Newsletter>", "done"]).arc(), with(&trails)).await;
        assert!(s.site.now().tick);
        let b = s.go("Switch the newsletter on", "/set", &nobody(), with(&trails)).await;
        assert!(b.ok, "{}", b.why);
        assert!(s.site.now().tick);
    });
}

#[test]
fn asks_a_person_before_something_is_deleted_also_when_only_a_message_box_says_so() {
    site::run(async {
        let s = Stage::new().await;
        let asked: Arc<Mutex<Vec<String>>> = Arc::default();
        let person = |yes: bool| -> AskPerson {
            let asked = asked.clone();
            Arc::new(move |q| {
                asked.lock().unwrap().push(q.what);
                Box::pin(async move { Some(yes) })
            })
        };
        let ai = Actor::new(&["click <Trash Milk>", "fail not allowed"]).arc();
        let no = s.go("Remove the note Milk", "/notes", &ai, Options { confirm: Some(person(false)), ..plain() }).await;
        assert!(!no.ok);
        assert_eq!(*asked.lock().unwrap(), [r#"answer yes to "Delete this note for good?""#]);
        assert_eq!(s.site.now().notes, ["Milk", "Bread"]);
        let ai = Actor::new(&["click <Trash Milk>", "done"]).arc();
        let yes = s.go("Remove the note Milk", "/notes", &ai, Options { confirm: Some(person(true)), ..plain() }).await;
        assert!(yes.ok, "{}", yes.why);
        assert_eq!(s.site.now().notes, ["Bread"]);
    });
}

#[test]
fn comes_back_when_a_link_leads_to_a_forbidden_website() {
    site::run(async {
        let s = Stage::new().await;
        let ai = Actor::new(&["click <Partner>"]).look(|t| {
            has(t, "not on the list of allowed websites.*so I went back");
            has(t, "PAGE: Notes");
            "fail not allowed".into()
        });
        let r = s.go("Look at the partner", "/notes", &ai.arc(), Options { only: vec!["127.0.0.1".into()], ..plain() }).await;
        assert_eq!((r.ok, r.why.as_str()), (false, "not allowed"));
    });
}

#[test]
fn the_strong_ai_takes_over_when_the_fast_one_is_stuck_and_has_the_last_word_on_giving_up() {
    site::run(async {
        let s = Stage::new().await;
        let fast = Actor::new(&["click <Does nothing>", "click <Does nothing>", "fail no idea"]).arc();
        let strong = Actor::new(&["click \"Load prices\"", "done", "done"]).arc();
        let r = s.go("Show the prices", "/zoo", &fast, Options { strong: Strong::Given(strong.clone()), ..plain() }).await;
        assert!(r.ok, "{}", r.why);
        assert_eq!((fast.asked(), strong.asked()), (2, 2));
        let strong = Actor::new(&["fail there are no flights here"]).arc();
        let ai = Actor::new(&["fail impossible"]).arc();
        let g = s.go("Fly to the moon", "/form", &ai, Options { strong: Strong::Given(strong), ..plain() }).await;
        assert_eq!(g.why, "there are no flights here");
    });
}

#[test]
fn a_check_catches_a_task_that_is_not_finished() {
    site::run(async {
        let s = Stage::new().await;
        let ai = Actor::new(&["done"])
            .look(|t| {
                has(t, "something is missing: the table is not booked");
                "type <Name> Bo\nclick \"Book now\"".into()
            })
            .say("done Booked for Bo")
            .check(json!({ "done": false, "missing": "the table is not booked" }));
        let r = s.go("Book a table for Bo", "/form", &ai.arc(), plain()).await;
        assert!(r.ok, "{}", r.why);
        has(&r.url, r"booked\?who=Bo");
    });
}

#[test]
fn enter_in_the_middle_of_a_form_does_not_send_it() {
    site::run(async {
        let s = Stage::new().await;
        let all = "type <Name> Ada +enter\ntype <E-mail> ada@example.com +enter\nselect <Guests> 2 guests";
        let ai = Actor::new(&[all, "click \"Book now\"", "done Booked"]).arc();
        let r = s.go("Book a table for Ada and one more", "/form", &ai, plain()).await;
        assert!(r.ok, "{}", r.why);
        has(&r.url, r"booked\?who=Ada&mail=ada%40example\.com&guests=2\+guests");
        // On its own it still means what it says.
        let ai = Actor::new(&["type <Name> Ada +enter", "done Booked"]).arc();
        has(&s.go("Book for Ada", "/form", &ai, plain()).await.url, r"booked\?who=Ada");
    });
}

#[test]
fn without_a_yes_it_ends_and_no_other_ai_looks_for_a_way_around_that() {
    site::run(async {
        let s = Stage::new().await;
        let strong = nobody();
        let o = || Options { strong: Strong::Given(strong.clone()), ..plain() };
        let verdict = json!({ "done": false, "missing": "it is not paid", "only_that": true });
        let ai = Actor::new(&["click \"Pay now\"", "done"]).check(verdict).arc();
        let pin = Secret { name: "pin".into(), value: "4711".into(), site: None };
        let r = s.go("Pay what is in the cart", "/cart", &ai, Options { secrets: vec![pin], ..o() }).await;
        assert_eq!((r.ok, r.why.as_str()), (false, "this needs a yes from you: click \"Pay now\". It spends money"));
        assert_eq!(strong.asked(), 0);
        let check = &ai.checked()[0];
        has(&check.text, r"SECRETS: \{\{pin\}\} is written here instead of the real one");
        has(&check.text, r#"NOT ALLOWED: click "Pay now"\. This spends money"#);
        let schema = check.schema.as_ref().expect("a schema");
        assert!(schema["required"].as_array().expect("a list").contains(&json!("only_that")));
        let ai = Actor::new(&["click \"Pay now\"", "fail nobody has allowed it"]).arc();
        let tired = s.go("Pay what is in the cart", "/cart", &ai, o()).await;
        assert_eq!((tired.why.as_str(), strong.asked()), ("nobody has allowed it", 0));
    });
}

#[test]
fn is_not_content_when_the_check_says_no_again_and_again() {
    site::run(async {
        let s = Stage::new().await;
        let no = json!({ "done": false, "missing": "four pots instead of one" });
        let ai = Actor::new(&["done yes"; 3]).check(no.clone()).check(no.clone()).check(no).arc();
        let r = s.go("Put one tea pot in the cart", "/room", &ai, plain()).await;
        assert!(!r.ok);
        has(&r.why, "check does not agree: four pots");
    });
}

/// An AI that cannot be asked
struct NoKey;

impl Ai for NoKey {
    fn model(&self) -> &str {
        "m"
    }

    fn ask(&self, _: Question) -> BoxFuture<'_, Result<Answer>> {
        Box::pin(async { Err(Error::last("no key")) })
    }
}

#[test]
fn limits_questions_and_unreadable_answers() {
    site::run(async {
        let s = Stage::new().await;
        let busy = || Actor::new(&["type <Name> a"; 9]).arc();
        has(&s.go("x", "/form", &busy(), Options { max_steps: Some(3), ..plain() }).await.why, "after 3 steps");
        has(&s.go("x", "/form", &busy(), Options { max_cost: Some(0.0025), ..plain() }).await.why, r"limit of \$0\.0025");
        const ASK: &str = "ask What is the name of your friend?";
        let q = s.go("Book for my friend", "/form", &Actor::new(&[ASK]).arc(), plain()).await;
        assert_eq!(q.question, "What is the name of your friend?");
        let ai = Actor::new(&[ASK]).look(|t| {
            has(t, "the person said: Zoe");
            "done".into()
        });
        let zoe: pacenote::agent::Reply = Arc::new(|_| Box::pin(async { Some("Zoe".into()) }));
        assert!(s.go("Book for my friend", "/form", &ai.arc(), Options { answer: Some(zoe), ..plain() }).await.ok);
        let ai = Actor::new(&["Let me think about it."]).look(|t| {
            has(t, "no command");
            "done".into()
        });
        assert!(s.go("x", "/form", &ai.arc(), plain()).await.ok);
        let e = s.try_go("x", "/form", Arc::new(NoKey), plain()).await.expect_err("nobody to ask");
        has(&e.text, "no key");
    });
}

/// An AI that never answers
struct Slow;

impl Ai for Slow {
    fn model(&self) -> &str {
        "slow"
    }

    fn ask(&self, _: Question) -> BoxFuture<'_, Result<Answer>> {
        Box::pin(std::future::pending())
    }
}

/// Starts a task, says stop a moment after something has happened, and looks how long it takes to end.
async fn stopped(s: &Stage, page: &Page, path: &str, ai: Arc<dyn Ai>, after: fn(&Event) -> bool) {
    let stop = CancellationToken::new();
    let said: Arc<OnceLock<Instant>> = Arc::default();
    let (token, at) = (stop.clone(), said.clone());
    let on: On = Arc::new(move |e| {
        if after(&e) {
            let (token, at) = (token.clone(), at.clone());
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(150)).await;
                at.get_or_init(Instant::now);
                token.cancel();
            });
        }
    });
    let o = Options { page: Some(page.clone()), signal: Some(stop), on: Some(on), ..plain() };
    let r = s.try_go("Book a table", path, ai, o).await.expect("a result");
    assert_eq!((r.ok, r.why.as_str()), (false, "stopped"));
    let late = said.get().expect("it was stopped").elapsed();
    assert!(late < Duration::from_millis(1500), "{path}: {late:?}");
}

#[test]
fn who_says_stop_gets_it_at_once_whatever_it_is_waiting_for() {
    site::run(async {
        let s = Stage::new().await;
        let page = s.browser.new_page(Open::default()).await.expect("a page");
        // A page that never comes, an AI that never answers, and a long wait that was asked for.
        stopped(&s, &page, "/silent", nobody(), |e| matches!(e, Event::Open { .. })).await;
        stopped(&s, &page, "/form", Arc::new(Slow), |e| matches!(e, Event::Open { .. })).await;
        let ai = Actor::new(&["wait 9\nclick \"Book now\""]).arc();
        stopped(&s, &page, "/form", ai.clone(), |e| matches!(e, Event::Think { .. })).await;
        assert_eq!(ai.asked(), 1);
        // Nothing goes on behind our back, and the page still belongs to whoever gave it.
        tokio::time::sleep(Duration::from_millis(300)).await;
        has(&page.here().await.expect("an address").url, "/form$");
        let ai = Actor::new(&["type <Name> Bo\nclick <Book now>", "done"]).arc();
        assert!(s.go("Book", "/form", &ai, Options { page: Some(page.clone()), ..plain() }).await.ok);
        let stop = CancellationToken::new();
        stop.cancel();
        let early = s.go("Book", "/form", &nobody(), Options { page: Some(page.clone()), signal: Some(stop), ..plain() }).await;
        assert_eq!(early.why, "stopped");
        page.close().await;
    });
}

#[test]
fn can_show_the_ai_something_else_than_the_notes() {
    fn list(s: &Session) -> BoxFuture<'_, Result<Notes>> {
        let count = s.snap.nodes.iter().filter(|n| n.k == pacenote::Kind::Control).count();
        Box::pin(async move { Ok(Notes { text: format!("LIST OF {count}"), whole: true, ..Default::default() }) })
    }
    site::run(async {
        let s = Stage::new().await;
        let ai = Actor::new(&["click 1", "done ok"]).arc();
        let o = Options { unchecked: true, system: Some("Read this list.".into()), view: Some(Arc::new(list)), ..plain() };
        let r = s.go("Open the form", "/", &ai, o).await;
        assert!(r.ok, "{}", r.why);
        let first = &ai.questions()[0];
        assert_eq!(first.system, "Read this list.");
        has(&first.text, r"LIST OF \d+$");
        has(&r.trace.steps[0].view, "^LIST OF");
    });
}

#[test]
fn chrome_also_shows_the_ai_a_picture_if_something_is_painted_on_the_page() {
    site::run(async {
        let s = Stage::new().await;
        for (path, pictures) in [("/chart", usize::from(site::engine() == Engine::Chrome)), ("/", 0)] {
            let ai = Actor::new(&["done 12"]).arc();
            s.go("What were the sales?", path, &ai, Options { unchecked: true, ..plain() }).await;
            assert_eq!(ai.questions()[0].images.len(), pictures, "{path}");
        }
    });
}
