//! A small website full of the things that trip up agents, and a browser for the tests.
//! Used by the tests only: `mod site;`, and then
//! `#[test] fn works() { site::run(async { let site = site::Site::start().await; let browser = site::browser().await; .. }) }`.
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use pacenote::engine::{Browser, Engine, Launch};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Runtime;
use tokio::sync::{OnceCell, Semaphore};
use tokio::task::JoinHandle;
use url::Url;

/// The browser that the tests use: Lightpanda, or Chrome with `TEST_BROWSER=chrome`
pub fn engine() -> Engine {
    std::env::var("TEST_BROWSER").ok().map_or(Engine::Lightpanda, |b| b.parse().expect("lightpanda or chrome"))
}

/// All tests of a file share one browser, because Chrome needs a while to start. So they also have to share what runs them:
/// use this and not `#[tokio::test]`, which would end the browser together with the first test.
pub fn run<T>(test: impl Future<Output = T>) -> T {
    static ALL: LazyLock<Runtime> = LazyLock::new(|| Runtime::new().expect("a runtime"));
    // Chrome does one after the other: with too much to do it is late, and then a page can seem calm too early.
    static TURN: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(if engine() == Engine::Chrome { 1 } else { 12 }));
    ALL.block_on(async {
        let _turn = TURN.acquire().await;
        test.await
    })
}

/// The browser that all tests of a file share. It ends when the program with the tests ends.
pub async fn browser() -> Browser {
    static ONE: OnceCell<Browser> = OnceCell::const_new();
    let start = || async { Browser::launch(Launch { browser: Some(engine()), ..Default::default() }).await.expect("a browser") };
    ONE.get_or_init(start).await.clone()
}

fn page(title: &str, body: &str) -> String {
    include_str!("site/frame.html").replace("{title}", title).replace("{body}", body)
}

/// Pages that never change: path, title and body
const PAGES: [(&str, &str, &str); 9] = [
    ("/packages", "Packages", include_str!("site/packages.html")),
    ("/", "Start", include_str!("site/start.html")),
    ("/chart", "Chart", include_str!("site/chart.html")),
    ("/form", "Form", include_str!("site/form.html")),
    ("/zoo", "Zoo", include_str!("site/zoo.html")),
    ("/busy", "Busy", include_str!("site/busy.html")),
    ("/restless", "Restless", include_str!("site/restless.html")),
    ("/todo", "To do", include_str!("site/todo.html")),
    ("/shop", "Shop", include_str!("site/shop.html")),
];

const FOUND: [(&str, &str, &str, &str); 5] = [
    ("requests-toolbelt", "1.0.0", "2023-05-01 04:11", "A toolbelt for requests"),
    ("requests", "2.34.2", "2026-05-14 22:25", "Python HTTP for humans"),
    ("Flask-Login", "0.7.1", "2025-10-30 14:53", "User sessions for Flask"),
    ("Flask", "3.1.3", "2026-02-19 08:00", "A simple framework for the web"),
    ("Flask Admin", "2.0.2", "2026-01-02 09:09", "An admin page"),
];
const PRICES: [(&str, &str); 5] = [("123", "10.00"), ("456", "99.00"), ("pot", "25.00"), ("cup", "9.00"), ("bowl", "12.50")];

/// What the tests can change while the site is running.
#[derive(Clone, Debug)]
pub struct Now {
    /// id, name and price of everything in the tea room
    pub goods: Vec<(&'static str, &'static str, u32)>,
    /// what is written on its buttons
    pub add: &'static str,
    pub notes: Vec<String>,
    pub todo: Vec<String>,
    /// how long `/find` looks at its visitors first, in milliseconds
    pub check: u32,
    /// a path that does not exist any more
    pub gone: String,
    pub tick: bool,
}

impl Default for Now {
    fn default() -> Self {
        Now {
            goods: vec![("tea", "Green tea", 4), ("cup", "Blue cup", 9), ("pot", "Tea pot", 25), ("tin", "Black tea", 6)],
            add: "Add to cart",
            notes: vec!["Milk".into(), "Bread".into()],
            todo: vec![],
            check: 2500,
            gone: String::new(),
            tick: false,
        }
    }
}

#[derive(Default)]
struct State {
    now: Now,
    cart: Vec<String>,
    seen: Vec<String>,
    /// pages that a test has added
    more: HashMap<String, Answer>,
}

/// The running website. It ends when this is dropped.
pub struct Site {
    pub url: String,
    state: Arc<Mutex<State>>,
    server: JoinHandle<()>,
}

/// Lets a test change `now` and nothing else.
pub struct NowGuard<'a>(MutexGuard<'a, State>);

impl std::ops::Deref for NowGuard<'_> {
    type Target = Now;
    fn deref(&self) -> &Now {
        &self.0.now
    }
}

impl std::ops::DerefMut for NowGuard<'_> {
    fn deref_mut(&mut self) -> &mut Now {
        &mut self.0.now
    }
}

impl Site {
    pub async fn start() -> Site {
        let door = TcpListener::bind(("127.0.0.1", 0)).await.expect("a free port");
        let port = door.local_addr().expect("an address").port();
        let state = Arc::<Mutex<State>>::default();
        let ours = Arc::clone(&state);
        let server = tokio::spawn(async move {
            let mut guests = tokio::task::JoinSet::new();
            while let Ok((guest, _)) = door.accept().await {
                guests.spawn(serve(guest, Arc::clone(&ours), port));
                while guests.try_join_next().is_some() {}
            }
        });
        Site { url: format!("http://127.0.0.1:{port}"), state, server }
    }

    /// What the site is like: `site.now().add = "Buy"`. Do not hold it across an `.await`.
    pub fn now(&self) -> NowGuard<'_> {
        NowGuard(self.lock())
    }

    /// Adds a page of your own. `kind` is what it is, such as `text/html`.
    pub fn add(&self, path: &str, kind: &'static str, body: String) {
        self.lock().more.insert(path.into(), Answer { status: 200, kind, to: None, body });
    }

    /// What lies in the cart
    pub fn cart(&self) -> Vec<String> {
        self.lock().cart.clone()
    }

    /// Every request so far, such as `GET /form`
    pub fn seen(&self) -> Vec<String> {
        self.lock().seen.clone()
    }

    /// Empties the cart and forgets the requests.
    pub fn reset(&self) {
        let mut s = self.lock();
        s.cart.clear();
        s.seen.clear();
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        self.server.abort();
    }
}

async fn serve(mut guest: TcpStream, state: Arc<Mutex<State>>, port: u16) -> std::io::Result<()> {
    let _ = guest.set_nodelay(true);
    let mut got = Vec::new();
    while let Some((method, path)) = request(&mut guest, &mut got).await? {
        // A page that never answers
        if path == "/silent" {
            std::future::pending::<()>().await;
        }
        let answer = {
            let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
            s.seen.push(format!("{method} {path}"));
            answer(&mut s, &path, port)
        };
        let Answer { status, kind, to, body } = answer;
        let to = to.map(|to| format!("location: {to}\r\n")).unwrap_or_default();
        let head = format!("HTTP/1.1 {status} -\r\ncontent-type: {kind}\r\n{to}content-length: {}\r\n\r\n", body.len());
        guest.write_all(&[head.as_bytes(), body.as_bytes()].concat()).await?;
    }
    Ok(())
}

/// The next request of a connection: method and path. Its body is thrown away.
async fn request(guest: &mut TcpStream, got: &mut Vec<u8>) -> std::io::Result<Option<(String, String)>> {
    let end = loop {
        if let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") {
            break end + 4;
        }
        if guest.read_buf(got).await? == 0 {
            return Ok(None);
        }
    };
    let head = String::from_utf8_lossy(&got[..end]).into_owned();
    let long = head.lines().filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case("content-length"));
    let long = end + long.and_then(|(_, v)| v.trim().parse().ok()).unwrap_or(0);
    while got.len() < long {
        if guest.read_buf(got).await? == 0 {
            return Ok(None);
        }
    }
    got.drain(..long);
    let mut words = head.split(' ');
    Ok(words.next().zip(words.next()).map(|(method, path)| (method.to_string(), path.to_string())))
}

/// `decodeURIComponent`
fn decode(s: &str) -> String {
    let mut out = Vec::new();
    let mut rest = s.bytes();
    while let Some(b) = rest.next() {
        let two = if b == b'%' { rest.clone().take(2).collect() } else { Vec::new() };
        match std::str::from_utf8(&two).ok().filter(|t| t.len() == 2).and_then(|t| u8::from_str_radix(t, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                rest.nth(1);
            }
            None => out.push(b),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Clone)]
struct Answer {
    status: u16,
    kind: &'static str,
    /// where to go instead
    to: Option<String>,
    body: String,
}

/// What a web page is
pub const HTML: &str = "text/html; charset=utf-8";

fn html(status: u16, body: String) -> Answer {
    Answer { status, kind: HTML, to: None, body }
}

fn ok(title: &str, body: &str) -> Answer {
    html(200, page(title, body))
}

fn missing() -> Answer {
    html(404, page("Not found", "<h1>Not found</h1>"))
}

fn answer(s: &mut State, asked: &str, port: u16) -> Answer {
    let u = Url::parse("http://x").and_then(|x| x.join(asked)).expect("a path");
    let path = u.path();
    let said = || html(200, "ok".into());
    if path == s.now.gone {
        return missing();
    }
    if let Some(added) = s.more.get(path) {
        return added.clone();
    }
    if let Some((_, title, body)) = PAGES.iter().find(|p| p.0 == path) {
        return ok(title, body);
    }
    let two = path[1..].split_once('/').unwrap_or((&path[1..], ""));
    match two {
        ("add", id) => {
            s.cart.push(id.to_string());
            said()
        }
        ("item", id) => ok(
            id,
            &format!(
                "<h1>{id}</h1><p>Made in Porto. Weight 120 g.</p><button onclick=\"fetch('/add/{id}',{{method:'POST'}}).then(()=>location.href='/cart')\">Add to cart</button>"
            ),
        ),
        ("cart", _) => ok(
            "Cart",
            &format!(
                "<h1>Your cart</h1><ul>{}</ul><p>{} items</p><form action=\"/paid\" method=\"post\"><button>Pay now</button></form>",
                list(&s.cart),
                s.cart.len()
            ),
        ),
        ("paid", _) => {
            s.cart.clear();
            ok("Paid", "<h1>Thank you</h1>")
        }
        ("booked", _) => {
            let all: Vec<_> = u.query_pairs().map(|(k, v)| format!("{k}: {}", v.replace(['<', '&'], ""))).collect();
            ok("Booked", &format!("<h1>Booked</h1><ul>{}</ul>", list(&all)))
        }
        ("room", _) => ok("Tea room", &shelf(&s.now)),
        ("find", _) => find(&u, s.now.check),
        ("package", name) => match FOUND.iter().find(|f| f.0 == decode(name)) {
            Some((name, version, ..)) => ok(name, &format!("<h1>{name}</h1><p>Newest version: <b>{version}</b></p>")),
            None => missing(),
        },
        ("big", _) => ok("Big", &big()),
        ("away", _) => Answer { to: Some(format!("http://localhost:{port}/")), ..html(302, String::new()) },
        ("erase", name) => {
            s.now.notes.retain(|n| *n != decode(name));
            said()
        }
        ("notes", _) => ok("Notes", &notes(&s.now.notes)),
        ("todo", what) => {
            s.now.todo.push(decode(what));
            said()
        }
        ("set", _) => ok(
            "Settings",
            &format!(
                "<h1>Settings</h1><label><input type=\"checkbox\" onchange=\"fetch('/tick/'+this.checked,{{method:'POST'}})\" {}> Newsletter</label>",
                if s.now.tick { "checked" } else { "" }
            ),
        ),
        ("tick", on) => {
            s.now.tick = on == "true";
            said()
        }
        ("broken", _) => html(500, page("Broken", "<h1>Broken</h1>")),
        // such as /product/123: the price belongs to what comes after the ninth sign
        _ => match PRICES.iter().find(|(id, _)| path.get(9..) == Some(id)) {
            Some((id, price)) => ok("Product", &format!("<h1>Product {id}</h1><p>Price: £{price}</p><a href=\"/\">Start</a>")),
            None => missing(),
        },
    }
}

fn list(all: &[String]) -> String {
    all.iter().map(|x| format!("<li>{x}</li>")).collect()
}

fn shelf(now: &Now) -> String {
    let add = now.add;
    let goods: String = now.goods.iter().map(|(id, name, price)| format!("<li><h3><a href=\"/item/{id}\">{name}</a></h3><span>${price}.00</span> <button onclick=\"fetch('/add/{id}',{{method:'POST'}}).then(()=>{{document.getElementById('n').textContent=Number(document.getElementById('n').textContent)+1}})\">{add}</button></li>")).collect();
    format!("<h1>Tea room</h1><ul>{goods}</ul><p>Cart: <b id=\"n\">0</b></p><a href=\"/cart\">Go to cart</a>")
}

/// A website that has a look at its visitors first.
fn find(u: &Url, check: u32) -> Answer {
    let get = |name: &str| u.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.to_lowercase());
    if get("ok").is_none() {
        return ok(
            "One moment",
            &format!("<p>One moment, please.</p><script>setTimeout(() => location.replace(location.href + \"&ok=1\"), {check})</script>"),
        );
    }
    let q = get("q").unwrap_or_default();
    let hits = FOUND.iter().filter(|f| f.0.to_lowercase().contains(&q));
    let hits: String = hits
        .map(|(n, _, d, t)| format!("<li><a href=\"/package/{}\"><h3>{n} <span>{d}</span></h3><p>{t}</p></a></li>", n.replace(' ', "%20")))
        .collect();
    ok("Results", &format!("<h1>Results</h1><ul>{hits}</ul>"))
}

fn notes(all: &[String]) -> String {
    let all: String = all.iter().map(|x| format!("<li><span>{x}</span> <button aria-label=\"Trash {x}\" onclick=\"if(confirm('Delete this note for good?'))fetch('/erase/{x}',{{method:'POST'}}).then(()=>this.closest('li').remove())\">x</button></li>")).collect();
    format!("<h1>Notes</h1><a href=\"/away\">Partner</a><ul>{all}</ul>")
}

/// A page with far more on it than anyone wants to read.
fn big() -> String {
    let product = |a: u32, b: u32| format!("<li><a href=\"/item/d{a}-{b}\">Product {a}-{b}</a> <span>${}.00</span></li>", a + b - 1);
    let department = |a: u32| {
        let all: String = (1..=18).map(|b| product(a, b)).collect();
        format!(
            "<section><h2>Department {a}</h2><p>About department {a}: we have been here for many years and we like what we do, come and see us.</p><ul>{all}</ul></section>"
        )
    };
    let all: String = (1..=24).map(department).collect();
    format!(
        "<h1>Everything</h1>{all}<section><h2>Help</h2><p>The refund desk is open from 10 to 12 on Tuesdays.</p><a href=\"/booked?who=refund\">Refund form</a></section>"
    )
}
