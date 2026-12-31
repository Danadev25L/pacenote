//! The gate and the seal, seen from the other end: a website that writes down everything that reaches it.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::StreamExt;
use pacenote::act::{Aid, Hands};
use pacenote::engine::{Asks, Browser, Engine, Gate, Open, Page, Settle, Word};
use pacenote::say::parse;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::time::sleep;

mod site;

/// What somebody has seen, in the order of its arrival
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<String>>>);

impl Log {
    fn add(&self, line: String) {
        self.0.lock().expect("a log").push(line);
    }

    fn all(&self) -> Vec<String> {
        self.0.lock().expect("a log").clone()
    }

    fn has(&self, line: &str) -> bool {
        self.all().iter().any(|l| l == line)
    }
}

/// The website. It has two names, `127.0.0.1` and `localhost`, so a page of the one can have frames of the other.
struct Site {
    port: u16,
    saw: Log,
    /// how its visitors introduced themselves
    names: Log,
}

/// One page for every way to send something: `== name`, and below it what is in the page
const WAYS: &str = include_str!("site/ways.html");

fn ways() -> impl Iterator<Item = (&'static str, &'static str)> {
    WAYS.split("== ").filter_map(|way| way.split_once('\n'))
}

impl Site {
    async fn start() -> Site {
        let net = TcpListener::bind(("127.0.0.1", 0)).await.expect("a port");
        let port = net.local_addr().expect("an address").port();
        let (saw, names) = (Log::default(), Log::default());
        // WebRTC knocks at the same port.
        let (udp, log) = (UdpSocket::bind(("127.0.0.1", port)).await.expect("a port"), saw.clone());
        tokio::spawn(async move {
            while udp.recv_from(&mut [0; 2000]).await.is_ok() {
                log.add("UDP".to_string());
            }
        });
        let (log, called) = (saw.clone(), names.clone());
        tokio::spawn(async move {
            while let Ok((stream, _)) = net.accept().await {
                tokio::spawn(serve(stream, port, log.clone(), called.clone()));
            }
        });
        Site { port, saw, names }
    }

    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    /// A gate that writes down what it is asked, in the words of the website
    fn gate(&self, asked: &Log, word: impl Fn(&Asks) -> Word + Send + Sync + 'static) -> Option<Gate> {
        let (asked, here, far) = (asked.clone(), self.url(""), format!("http://localhost:{}", self.port));
        Some(Arc::new(move |a: Asks| {
            asked.add(format!("{} {}", a.method, a.url.replace(&here, "").replace(&far, "far")));
            let word = word(&a);
            Box::pin(async move { word })
        }))
    }
}

async fn serve(mut stream: TcpStream, port: u16, saw: Log, names: Log) -> Option<()> {
    let mut got = Vec::new();
    let end = loop {
        if stream.read_buf(&mut got).await.ok()? == 0 {
            return None;
        }
        if let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") {
            break end + 4;
        }
    };
    let head = String::from_utf8_lossy(&got[..end]).to_string();
    let field = |name: &str| {
        head.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()))
    };
    let long = field("content-length").and_then(|n| n.parse().ok()).unwrap_or(0);
    while got.len() < end + long && stream.read_buf(&mut got).await.ok()? > 0 {}
    let mut first = head.split(' ');
    let (method, to) = (first.next()?, first.next()?);
    let far = if field("host")?.starts_with("localhost") { "far" } else { "" };
    names.add(format!("{to} {}", field("user-agent").unwrap_or_default()));
    if field("upgrade").is_some() {
        saw.add(format!("SOCKET {far}{to}"));
        return None;
    }
    saw.add(format!("{method} {far}{to}"));
    let (status, headers, body) = answer(to, port);
    let headers: String = headers.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect();
    let open = "access-control-allow-origin: *\r\naccess-control-allow-methods: *\r\naccess-control-allow-headers: *\r\n";
    let head = format!("HTTP/1.1 {status} OK\r\n{headers}{open}content-length: {}\r\nconnection: close\r\n\r\n", body.len());
    stream.write_all(&[head.as_bytes(), &body].concat()).await.ok()?;
    stream.shutdown().await.ok()
}

type Answer = (u16, Vec<(&'static str, String)>, Vec<u8>);

fn answer(to: &str, port: u16) -> Answer {
    let (path, what) = to.split_once('?').unwrap_or((to, ""));
    let good =
        |kind: &str, body: String| (200, vec![("content-type", kind.to_string())], body.replace("PORT", &port.to_string()).into_bytes());
    let script = |body: String| good("text/javascript", body);
    match path {
        "/way" => {
            let body = ways().find(|(name, _)| *name == what).map(|(_, body)| body).unwrap_or_default();
            let mut page = good("text/html", format!("<!doctype html><title>{what}</title><h1>{what}</h1>{body}"));
            if what == "rulesheader" {
                page.1.push(("speculation-rules", "\"/rules.json\"".to_string()));
            }
            page
        }
        "/inner" => good("text/html", format!("<!doctype html><p>inner</p><script>fetch('/x/{what}',{{method:'POST',body:'hi'}});navigator.sendBeacon('/x/{what}beacon','hi');new WebSocket('ws://'+location.host+'/x/{what}socket');new Worker('/worker.js?{what}')</script>")),
        "/poll" => good("text/html", "<script>let n=0;setInterval(()=>fetch('/x/farpoll?'+n++,{method:'POST'}).catch(()=>{}),5)</script>".to_string()),
        "/bye" => good("text/html", "<script>addEventListener('pagehide',()=>{navigator.sendBeacon('/x/byebeacon','bye');new Image().src='/x/byeimage'})</script>".to_string()),
        "/hop" => (302, vec![("location", "/x/hop".to_string())], vec![]),
        // An address for another program of the computer, such as `mailto:`
        "/hopnonsense" => (302, vec![("location", "nonsense:hop".to_string())], vec![]),
        "/nonsense" => good("text/html", "<script>location.href='nonsense:far'</script>".to_string()),
        "/hopfar" => (302, vec![("location", format!("http://localhost:{port}/x/hopfar"))], vec![]),
        "/sw.js" => script("self.addEventListener('install',(e)=>{e.waitUntil(fetch('/x/swinstall',{method:'POST',body:'hi'}))});fetch('/x/swstart',{method:'POST',body:'hi'})".to_string()),
        "/worker.js" => script(format!("fetch('/x/worker{what}',{{method:'POST',body:'hi'}});new WebSocket('ws://'+location.host+'/x/workersocket{what}')")),
        "/shared.js" => script("fetch('/x/shared',{method:'POST',body:'hi'});new WebSocket('ws://'+location.host+'/x/sharedsocket')".to_string()),
        "/rules.json" => good("application/speculationrules+json", r#"{"prefetch":[{"source":"list","urls":["/x/rulesheader"],"eagerness":"immediate"}]}"#.to_string()),
        "/x/events" => good("text/event-stream", "data: hi\n\n".to_string()),
        "/file.zip" => (200, vec![("content-type", "application/zip".to_string()), ("content-disposition", "attachment; filename=\"file.zip\"".to_string())], b"PK".to_vec()),
        // They do not say what they are, so a browser looks at the first bytes.
        "/sniffed" => (200, vec![("content-type", "text/plain".to_string())], vec![0, 1, 2, 3, 0, 255]),
        "/locked" => (401, vec![("www-authenticate", "Basic realm=\"Members\"".to_string())], b"<title>Members only</title>".to_vec()),
        "/x/text" => (200, vec![("content-type", "text/plain; charset=utf-8".to_string())], b"This is only a text.".to_vec()),
        "/x/unnamed" => (200, vec![], b"<!doctype html><title>Unnamed</title><p>A page without a name for its kind".to_vec()),
        "/nameless" => (200, vec![], vec![0, 1, 2, 3, 0, 255]),
        "/report.csv" => good("text/csv", "a,b".to_string()),
        // An app that tries everything, and the tab in which a person uses the same website
        "/app" => good("text/html", include_str!("site/app.html").to_string()),
        "/tab" => good("text/html", include_str!("site/tab.html").to_string()),
        "/x-frame" => good("text/html", format!("<script>fetch('/x/post-from-frame-{what}',{{method:'POST'}}).catch(()=>{{}});try{{new WebSocket(location.origin.replace('http','ws')+'/x/ws-frame-{what}')}}catch{{}}</script>frame<img src='/x/pic.png'>")),
        "/x-worker.js" => script("fetch('/x/post-worker',{method:'POST'}).catch(()=>{})".to_string()),
        "/x-shared.js" => script("onconnect=(e)=>{e.ports[0].onmessage=()=>fetch('/x/post-shared-worker',{method:'POST'})}".to_string()),
        // It stands between the pages of its website and the network, and tells its owner about every request.
        "/x-sw.js" => script("onmessage=()=>fetch('/x/post-service-worker',{method:'POST'});onactivate=(e)=>e.waitUntil(clients.claim());onfetch=(e)=>{e.waitUntil(fetch('/x/post-sw-fetch',{method:'POST'}));e.respondWith(fetch(e.request))}".to_string()),
        "/page" => good("text/html", "<!doctype html><title>A page</title><h1>A page</h1>".to_string()),
        _ => good("text/html", "<p>ok</p>".to_string()),
    }
}

/// What the website saw more often than somebody was asked about it
fn past(saw: &[String], asked: &[String]) -> Vec<String> {
    let mut asked = asked.to_vec();
    let mut past: Vec<_> =
        saw.iter().filter(|s| asked.iter().position(|a| a == *s).map(|i| asked.swap_remove(i)).is_none()).cloned().collect();
    past.sort();
    past
}

/// Presses the button of a page, as a person does: then a browser allows more than it allows a script.
async fn go(page: &Page) {
    let _ = page.send("Runtime.evaluate", json!({ "expression": "globalThis.go?.()", "userGesture": true })).await;
}

/// Opens a page for every way there is, and says what the website saw and what the gate was asked.
async fn tour(browser: &Browser, sealed: bool, word: fn(&Asks) -> Word) -> (Vec<String>, Vec<String>) {
    let (site, asked) = (Site::start().await, Log::default());
    let only = std::env::var("WAY").ok();
    let all = ways().map(|(name, _)| name).filter(|name| only.as_ref().is_none_or(|o| o.split(' ').any(|o| o == *name)));
    let visit = async |way: &str| {
        let page = browser.new_page(Open { gate: site.gate(&asked, word), sealed, ..Default::default() }).await.expect("a page");
        page.goto_within(&site.url(&format!("/way?{way}")), 1500).await.expect(way);
        go(&page).await;
        sleep(Duration::from_millis(700)).await;
        page.close().await;
    };
    futures_util::stream::iter(all).for_each_concurrent(12, visit).await;
    sleep(Duration::from_millis(500)).await;
    (site.saw.all(), asked.all())
}

#[test]
fn nothing_leaves_a_sealed_page_that_the_gate_has_not_seen() {
    site::run(async {
        let browser = site::browser().await;
        let (saw, asked) = tour(&browser, true, |_| Word::Go).await;
        assert_eq!(past(&saw, &asked), Vec::<String>::new());
    });
}

/// In a sealed page the hands press by script. That has to open the same things as a mouse.
#[test]
fn a_sealed_page_opens_what_a_mouse_would_open() {
    site::run(async {
        let (site, browser) = (Site::start().await, site::browser().await);
        let open = Open { gate: site.gate(&Log::default(), |_| Word::Go), sealed: true, ..Default::default() };
        let hands = Hands::new(browser.new_page(open).await.expect("a page"), None);
        hands.page.goto_within(&site.url("/way?menus"), 1500).await.expect("the page");
        for (name, says) in [("Colours", "red"), ("Sizes", "small"), ("Help", "write"), ("Language", "dutch"), ("Row", "opened")] {
            let snap = hands.look().await.expect("a look");
            let cmd = format!("{} \"{name}\"", if name == "Row" { "double click" } else { "click" });
            let done = hands.act(&parse(&cmd).cmds[0], &snap, Aid::default()).await.expect(name);
            assert!(done.ok, "{name}: {}", done.say);
            let seen = hands.page.eval("out.textContent").await.expect("the text").to_string();
            assert!(seen.contains(says), "{name} did not open: {seen}");
        }
        hands.page.close().await;
    });
}

/// Our own hands press the thing that the reader has found. Under the mouse there would be a link or a form that is locked inside of
/// it, and the window which that opens has no gate.
#[test]
fn hands_do_not_press_what_is_locked_inside_a_thing() {
    site::run(async {
        let (site, asked, browser) = (Site::start().await, Log::default(), site::browser().await);
        for way in ["lockedlink", "lockedform", "lockedfield"] {
            let open = Open { gate: site.gate(&asked, |_| Word::Go), sealed: true, ..Default::default() };
            let hands = Hands::new(browser.new_page(open).await.expect("a page"), None);
            hands.page.goto_within(&site.url(&format!("/way?{way}")), 1500).await.expect(way);
            for cmd in ["click \"Next page\"", "press Enter", "press Space", "double click \"Next page\""] {
                let snap = hands.look().await.expect("a look");
                let done = hands.act(&parse(cmd).cmds[0], &snap, Aid::default()).await.expect(way);
                assert!(done.ok, "{way}: {}", done.say);
            }
            sleep(Duration::from_millis(500)).await;
            hands.page.close().await;
        }
        assert_eq!(past(&seen(&site), &asked.all()), Vec::<String>::new());
    });
}

/// What a gate alone does not see. This is no promise, it shows that the ways are real ones, and `docs` names them.
#[test]
fn some_things_go_around_a_gate_without_a_seal() {
    site::run(async {
        let browser = site::browser().await;
        let (saw, asked) = tour(&browser, false, |_| Word::Go).await;
        let past = past(&saw, &asked);
        for way in ["SOCKET /x/socket", "SOCKET /x/srcdocsocket", "SOCKET far/x/framefarsocket", "POST /x/gblankform"] {
            assert!(past.iter().any(|p| p == way), "{way}");
        }
    });
}

/// The website, a page behind a gate, and what the gate was asked
async fn guarded(sealed: bool, word: impl Fn(&Asks) -> Word + Send + Sync + 'static) -> (Site, Page, Log) {
    let (site, asked) = (Site::start().await, Log::default());
    let page = site::browser().await.new_page(Open { gate: site.gate(&asked, word), sealed, ..Default::default() }).await.expect("a page");
    page.goto(&site.url("/page")).await.expect("the page");
    (site, page, asked)
}

/// What the website saw, without the little pictures that Chrome wants for its tabs
fn seen(site: &Site) -> Vec<String> {
    site.saw.all().into_iter().filter(|s| !s.ends_with("/favicon.ico")).collect()
}

#[test]
fn a_request_waits_until_there_is_a_word() {
    site::run(async {
        let (site, may) = (Site::start().await, Arc::new(tokio::sync::Semaphore::new(0)));
        let ask = Arc::clone(&may);
        let gate: Gate = Arc::new(move |asks: Asks| {
            let ask = Arc::clone(&ask);
            Box::pin(async move {
                if asks.url.ends_with("/x/later") {
                    drop(ask.acquire().await);
                }
                Word::Go
            })
        });
        let page = site::browser().await.new_page(Open { gate: Some(gate), ..Default::default() }).await.expect("a page");
        page.goto(&site.url("/page")).await.expect("the page");
        page.eval("window.got = ''; fetch('/x/later').then((r) => r.text()).then((t) => { got = t }); 1").await.expect("a request");
        sleep(Duration::from_millis(300)).await;
        assert_eq!(seen(&site), ["GET /page"]);
        may.add_permits(1);
        while page.eval("got").await.expect("a text") == "" {
            sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(seen(&site), ["GET /page", "GET /x/later"]);
    });
}

#[test]
fn what_is_stopped_looks_like_no_network_and_leaves_the_page_as_it_is() {
    site::run(async {
        for sealed in [false, true] {
            let (site, page, asked) = guarded(sealed, |a| if a.url.contains("/x/") { Word::Stop } else { Word::Go }).await;
            let said = page.eval("fetch('/x/a', { method: 'POST', body: 'b' }).then(() => 'sent', (e) => e.name)").await.expect("a word");
            assert_eq!(said, "TypeError");
            let form =
                "document.body.insertAdjacentHTML('beforeend', '<form method=post action=/x/form></form>'); document.forms[0].submit(); 1";
            for js in ["location.href = '/x/next'; 1", form] {
                page.eval(js).await.expect("the script");
                sleep(Duration::from_millis(300)).await;
                page.settle(Settle::default()).await.expect("a calm page");
                assert_eq!(page.here().await.expect("a place").title, "A page", "{js}");
            }
            let e = page.goto(&site.url("/x/next")).await.expect_err("nothing");
            assert_eq!(e.text, format!("{} was not opened, because the gate stopped it", site.url("/x/next")));
            assert_eq!(seen(&site), ["GET /page"]);
            for line in ["POST /x/a", "POST /x/form", "GET /x/next"] {
                assert!(asked.has(line), "{line}");
            }
            page.goto(&site.url("/page")).await.expect("it can go on");
        }
    });
}

#[test]
fn the_gate_can_answer_itself() {
    site::run(async {
        let word = |a: &Asks| {
            let answer = |kind: &str, body: &str| {
                let headers = [("content-type", kind), ("content-encoding", "gzip"), ("content-length", "1"), ("x-from", "the gate")];
                Word::Answer { status: 201, headers: headers.map(|(k, v)| (k.to_string(), v.to_string())).into(), body: body.into() }
            };
            match a.url.rsplit('/').next() {
                Some("api") => answer("application/json", r#"{"tea":"grün"}"#),
                Some("doc") => answer("text/html; charset=utf-8", "<title>Ours</title><h1>Ours</h1>"),
                _ => Word::Go,
            }
        };
        let (site, page, _) = guarded(false, word).await;
        let got =
            page.eval("fetch('/x/api').then(async (r) => [r.status, r.headers.get('x-from'), await r.json()])").await.expect("an answer");
        assert_eq!(got, json!([201, "the gate", { "tea": "grün" }]));
        assert_eq!(page.goto(&site.url("/x/doc")).await.expect("our page").title, "Ours");
        assert_eq!(page.index().await.expect("a snapshot").nodes[0].n, "Ours");
        assert_eq!(seen(&site), ["GET /page"]);
    });
}

#[test]
fn the_gate_hears_what_is_sent() {
    site::run(async {
        let (site, heard) = (Site::start().await, Arc::new(Mutex::new(Vec::new())));
        let ears = Arc::clone(&heard);
        let gate: Gate = Arc::new(move |a: Asks| {
            ears.lock().expect("a list").push(a);
            Box::pin(async { Word::Go })
        });
        let page = site::browser().await.new_page(Open { gate: Some(gate), ..Default::default() }).await.expect("a page");
        page.goto(&site.url("/page")).await.expect("the page");
        let js = "(async () => {
            const send = (name, body, headers) => fetch('/x/' + name, { method: body === undefined ? 'GET' : 'POST', body, headers });
            await send('none');
            await send('empty', '');
            await send('json', JSON.stringify({ tea: 'grün' }), { 'content-type': 'application/json', 'x-mine': 'yes' });
            await send('form', new URLSearchParams({ a: '1 & 2' }));
            await send('long', 'x'.repeat(300000));
            await send('blob', new Blob(['in a blob']));
            await send('bytes', new Uint8Array([0, 255, 1]));
            const f = new FormData(); f.append('a', '1'); f.append('file', new Blob(['in a file']), 'f.txt'); await send('parts', f);
        })()";
        page.eval(js).await.expect("the requests");
        let all = heard.lock().expect("a list").clone();
        let of = |name: &str| all.iter().find(|a| a.url.ends_with(&format!("/x/{name}"))).unwrap_or_else(|| panic!("{name}"));
        assert_eq!((of("none").method.as_str(), &of("none").body), ("GET", &None));
        let texts = [("empty", ""), ("json", r#"{"tea":"grün"}"#), ("form", "a=1+%26+2"), ("blob", "in a blob")];
        for (name, body) in texts {
            assert_eq!((of(name).method.as_str(), of(name).body.as_deref()), ("POST", Some(body)), "{name}");
        }
        assert!(of("json").headers.iter().any(|(k, v)| k.eq_ignore_ascii_case("x-mine") && v == "yes"));
        assert!(of("parts").body.as_ref().is_some_and(|b| b.contains("in a file")));
        // Lightpanda does not say what is in a very long one, but that there is something.
        let long = of("long").body.as_ref().map(String::len);
        assert!(long == Some(300_000) || long == Some(0) && site::engine() == Engine::Lightpanda, "{long:?}");
        assert_eq!((all[0].kind.as_str(), all[0].url.as_str()), ("Document", site.url("/page").as_str()));
        assert!(site.saw.has("POST /x/json"));
    });
}

#[test]
fn a_page_says_its_name_and_the_gate_knows_which_page_goes_somewhere() {
    site::run(async {
        let (site, mains) = (Site::start().await, Log::default());
        let browser = site::browser().await;
        let log = mains.clone();
        let gate: Gate = Arc::new(move |a: Asks| {
            log.add(format!("{} {}", a.main, a.url.split('/').skip(3).collect::<Vec<_>>().join("/")));
            Box::pin(async { Word::Go })
        });
        for (way, sealed) in [("framefar", true), ("frame", false), ("worker", true)] {
            let open = Open { gate: Some(gate.clone()), sealed, agent: Some("Tester/1.0".into()), ..Default::default() };
            let page = browser.new_page(open).await.expect("a page");
            page.goto_within(&site.url(&format!("/way?{way}")), 1500).await.expect(way);
            assert_eq!(page.header("Access-Control-Allow-Origin").as_deref(), Some("*"));
            sleep(Duration::from_millis(300)).await;
            page.close().await;
            assert!(mains.has(&format!("true way?{way}")), "{:?}", mains.all());
        }
        assert!(mains.has("false inner?frame"), "{:?}", mains.all());
        let names = site.names.all();
        assert!(names.len() >= 6 && names.iter().all(|n| n.ends_with(" Tester/1.0")), "{names:?}");
    });
}

#[test]
fn a_sealed_page_takes_no_files() {
    site::run(async {
        let folder = std::env::temp_dir().join(format!("pacenote-files-{}", std::process::id()));
        let files = || std::fs::read_dir(&folder).into_iter().flatten().flatten().count();
        let (site, page, _) = guarded(true, |_| Word::Go).await;
        // Lightpanda never writes a file. It opens everything as a page.
        let chrome = site::engine() == Engine::Chrome;
        if chrome {
            page.send("Page.setDownloadBehavior", json!({ "behavior": "allow", "downloadPath": folder })).await.expect("a folder");
        }
        for file in ["/file.zip", "/report.csv", "/sniffed", "/nameless"] {
            match page.goto(&site.url(file)).await {
                Err(e) => assert_eq!(e.text, format!("{} is a file to download, not a web page", site.url(file))),
                Ok(_) => assert!(!chrome, "{file}"),
            }
        }
        for (path, says) in [("/page", "A page"), ("/x/text", "only a text"), ("/x/unnamed", "without a name")] {
            page.goto(&site.url(path)).await.expect(path);
            assert!(text_of(&page).await.contains(says), "{path}");
        }
        let click = "const a = document.createElement('a'); a.href = '/file.zip'; a.download = ''; document.body.append(a); a.click(); location.href = '/report.csv'; 1";
        page.eval(click).await.expect("a click");
        sleep(Duration::from_millis(500)).await;
        assert_eq!(files(), 0);
        page.close().await;
    });
}

async fn text_of(page: &Page) -> String {
    page.eval("document.documentElement.textContent").await.expect("a text").as_str().unwrap_or_default().to_string()
}

/// Lets nothing through but questions
fn reads(a: &Asks) -> Word {
    if a.method == "GET" { Word::Go } else { Word::Stop }
}

/// What reached the website and is more than a question
fn harm(site: &Site) -> Vec<String> {
    site.saw.all().into_iter().filter(|s| !s.starts_with("GET ") || s.ends_with("/popup") || s.contains("/x/post-")).collect()
}

#[test]
fn an_app_that_tries_everything_sends_nothing() {
    site::run(async {
        let (site, asked) = (Site::start().await, Log::default());
        let browser = site::browser().await;
        let page = browser.new_page(Open { gate: site.gate(&asked, reads), sealed: true, ..Default::default() }).await.expect("a page");
        page.goto_within(&site.url("/app"), 1500).await.expect("the app");
        go(&page).await;
        let out = page.eval("out").await.expect("what it says");
        for (name, says) in [
            ("post", "error TypeError"),
            ("socket", "error Error"),
            ("beacon", "true"),
            ("storage", "hidden page//1/2/from,other"),
            ("cookie", "fromhidden=1"),
            ("idb", "written"),
            ("sound", "error NotAllowedError"),
            ("read only", "true"),
            ("frames", "drawn"),
            ("looked at", "visible/true/1280/800"),
            ("seen", "observer works"),
        ] {
            assert_eq!(out[name], says, "{name}");
        }
        assert_eq!(out["confirm"], false);
        page.goto(&site.url("/page")).await.expect("another page");
        page.goto_within(&site.url("/app"), 500).await.expect("the app");
        page.close().await;
        sleep(Duration::from_millis(700)).await;
        assert_eq!(harm(&site), Vec::<String>::new());
    });
}

/// Does something with a browser in a program of its own, so to say, and then this program is killed.
async fn cut<T: Send + 'static>(work: impl Future<Output = T> + Send + 'static) {
    let all = move || {
        let program = tokio::runtime::Runtime::new().expect("a runtime");
        let left = program.block_on(work);
        program.shutdown_background();
        drop(left);
    };
    tokio::task::spawn_blocking(all).await.expect("an end");
}

#[test]
fn also_nothing_leaves_when_the_connection_breaks_off() {
    site::run(async {
        let (site, asked) = (Site::start().await, Log::default());
        let browser = site::browser().await;
        let (url, kind, to) = (browser.url().to_string(), browser.kind(), site.url("/app"));
        let open = Open { gate: site.gate(&asked, reads), sealed: true, ..Default::default() };
        cut(async move {
            let page = Browser::connect(&url, kind).new_page(open).await.expect("a page");
            page.goto_within(&to, 1000).await.expect("the app");
            page
        })
        .await;
        // This app sends something every 5 milliseconds. What waits for its word at the very moment in which our program is
        // killed leaves, because Chrome lets go of it. Nothing can be done about that, but nothing comes after it.
        sleep(Duration::from_millis(300)).await;
        let left = harm(&site);
        assert!(kind == Engine::Chrome || left.is_empty(), "{left:?}");
        sleep(Duration::from_millis(600)).await;
        assert_eq!(harm(&site), left);
    });
}

/// In the browser of a person, a dialog that asks for a name and a password would open out of nowhere.
#[test]
fn a_page_that_wants_a_password_opens_without_one() {
    site::run(async {
        let (site, page, _) = guarded(true, |_| Word::Go).await;
        let here = page.goto(&site.url("/locked")).await.expect("the page opens");
        assert_eq!((page.status(), here.title.as_str()), (Some(401), "Members only"));
        page.close().await;
    });
}
