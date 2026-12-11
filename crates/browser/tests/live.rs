//! The real Chromium, opt-in: `just browser-live [path]`, or
//! `OVRA_BROWSER_LIVE=<chromium> cargo test -p ovra-browser --test live -- --ignored`
//! (no path: the browser on `PATH`).
//! It runs without the Ovra sandbox (a pass-through one), against pages
//! served on loopback, to prove the pipe, the screencast, input, snapshots
//! and picks against the browser itself, that popups are closed before
//! they load, and that a cross-site frame's navigations are held.

use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ovra_browser::ChromiumBrowser;
use ovra_services::protocol::agents::SessionId;
use ovra_services::protocol::browser::{FrameMetadata, MouseButton, PageId, PageInfo};
use ovra_services::{
    BoxFuture, Browser, BrowserSink, CommandLine, ElementRef, PageAction, ProfileNetwork,
    Profiling, Result, Sandbox, SandboxProfile, SandboxStatus,
};

const PAGE: &str = r#"<!doctype html><title>Live</title>
<main><h1>Agent browser</h1>
<button id="save" class="btn primary" data-source="src/Save.tsx:12" style="color: rgb(255, 0, 0)"
  onclick="this.textContent = 'Saved'; console.log('clicked', 1)">Save</button>
<input aria-label="Email">
<button onclick="window.open('/popup', '_blank', 'noopener'); this.textContent = 'Opened'">Popup</button>
<a href="/tab" target="_blank">Tab</a></main>"#;

/// A frame of the other origin (`localhost`, where the page is
/// `127.0.0.1`: another site, so another process) that navigates itself.
const HOST: &str =
    r#"<!doctype html><title>Host</title><iframe src="http://localhost:PORT/inner"></iframe>"#;
const INNER: &str = r#"<!doctype html><script>onload = () => { location.href = '/next' }</script>"#;

#[derive(Debug)]
struct PassThrough;

impl Sandbox for PassThrough {
    fn status(&self) -> SandboxStatus {
        SandboxStatus::Available {
            name: "none (live test)".into(),
            gaps: Vec::new(),
        }
    }
    fn wrap(&self, _: &SandboxProfile, line: CommandLine) -> Result<CommandLine> {
        Ok(line)
    }
}

#[derive(Debug, Default)]
struct Sink {
    frames: Mutex<Vec<FrameMetadata>>,
    asked: Mutex<Vec<String>>,
    /// An origin allowed the first time only.
    once: Mutex<Option<String>>,
}

impl BrowserSink for Sink {
    fn frame(&self, _: &PageId, jpeg: String, metadata: FrameMetadata) {
        assert!(jpeg.starts_with("/9j/"), "a JPEG in base64");
        self.frames.lock().expect("frames").push(metadata);
    }
    fn page(&self, _: PageInfo) {}
    fn closed(&self, _: &PageId) {}
    fn navigation(&self, _: &PageId, origin: String) -> BoxFuture<'_, bool> {
        let mut asked = self.asked.lock().expect("asked");
        let again = asked.contains(&origin);
        let allow = !(again && self.once.lock().expect("once").as_ref() == Some(&origin));
        asked.push(origin);
        Box::pin(async move { allow })
    }
}

type Served = Arc<Mutex<Vec<String>>>;

/// Serves `page(path)` to every request on a loopback port; the paths
/// asked for, in order.
fn serve(page: impl Fn(&str) -> String + Send + 'static) -> (u16, Served) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let served = Served::default();
    let paths = served.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            let _ = reader.read_line(&mut line);
            let path = line.split(' ').nth(1).unwrap_or("/").to_owned();
            while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                line.clear();
            }
            let body = page(&path);
            paths.lock().expect("paths").push(path);
            let head = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            let mut stream = reader.into_inner();
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body.as_bytes());
        }
    });
    (port, served)
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(tokio::time::Instant::now() < deadline, "no {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs the real Chromium: just browser-live"]
async fn the_real_chromium_over_the_pipe() {
    // Empty or unset: the browser on `PATH`.
    let chromium = std::env::var_os("OVRA_BROWSER_LIVE").filter(|p| !p.is_empty());
    let browser = ChromiumBrowser::new(Arc::new(PassThrough), chromium.map(Into::into));
    assert!(matches!(browser.status(), SandboxStatus::Available { .. }));
    let work = std::env::temp_dir();
    let profile = SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_services::ProfileKind::Browser,
        agent_state: None,
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: work,
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network: ProfileNetwork::Blocked,
    };
    let sink = Arc::new(Sink::default());
    let (other, other_served) = serve(|path| match path {
        "/inner" => INNER.to_owned(),
        _ => "next".to_owned(),
    });
    let (port, served) = serve(move |path| match path {
        "/host" => HOST.replace("PORT", &other.to_string()),
        _ => PAGE.to_owned(),
    });
    let url = format!("http://127.0.0.1:{port}/");
    let session = SessionId("live".into());
    let started = std::time::Instant::now();
    let sink_dyn: Arc<dyn BrowserSink> = sink.clone();
    let page = browser
        .open(
            session.clone(),
            profile,
            url.clone(),
            Some((800, 600)),
            sink_dyn,
        )
        .await
        .expect("open");
    eprintln!("opened in {:?}: {page:?}", started.elapsed());
    assert_eq!(page.title, "Live");
    assert_eq!(
        sink.asked.lock().expect("asked").as_slice(),
        [url.trim_end_matches('/')]
    );
    let page = page.id;

    browser.screencast(&page, true).expect("screencast");
    until("frame", || !sink.frames.lock().expect("frames").is_empty()).await;
    eprintln!("first frame: {:?}", sink.frames.lock().expect("frames")[0]);

    let snapshot = browser.snapshot(&page, None, None).await.expect("snapshot");
    eprintln!("{snapshot}");
    let button = snapshot
        .lines()
        .find(|l| l.contains("button \"Save\""))
        .and_then(|l| l.split("[ref=").nth(1))
        .map(|r| r.trim_end_matches(']').to_owned())
        .expect("a ref for the button");
    let click = PageAction::Click {
        target: button,
        button: MouseButton::Left,
        double: false,
        modifiers: 0,
    };
    browser.act(&page, click).await.expect("click");
    let wait = PageAction::WaitFor {
        text: Some("Saved".into()),
        text_gone: None,
        timeout: Duration::from_secs(5),
    };
    browser.act(&page, wait).await.expect("saved");
    let console = browser.console(&page, 0, 10).expect("console");
    assert!(console.iter().any(|e| e.text == "clicked 1"), "{console:?}");
    let network = browser.network(&page, 0, 10).expect("network");
    assert!(
        network
            .iter()
            .any(|e| e.url == url && e.status == Some(200)),
        "{network:?}"
    );

    let pick = browser.pick_at(&page, 0, 0, 0).await;
    eprintln!("pick at 0,0: {:?}", pick.map(|p| p.tag));
    let snapshot = browser.snapshot(&page, None, None).await.expect("snapshot");
    let saved = snapshot
        .lines()
        .find(|l| l.contains("button \"Saved\""))
        .and_then(|l| l.split("[ref=").nth(1))
        .map(|r| r.trim_end_matches(']').to_owned())
        .expect("the button again");
    let inspected = browser
        .inspect(&page, ElementRef::Ref(saved))
        .await
        .expect("inspect");
    eprintln!("inspected: {:#?}", inspected.element);
    assert!(inspected.png.starts_with(b"\x89PNG"));
    let rect = inspected.element.rect;
    let pick = browser
        .pick_at(&page, rect.x + rect.width / 2, rect.y + rect.height / 2, 0)
        .await
        .expect("pick");
    assert_eq!(
        (pick.tag.as_str(), pick.locator.as_str()),
        ("button", "button \"Saved\"")
    );
    assert_eq!(pick.id.as_deref(), Some("save"));
    assert_eq!(
        pick.styles.get("color").map(String::as_str),
        Some("rgb(255, 0, 0)")
    );
    assert_eq!(pick.source.and_then(|s| s.line), Some(12));
    let parent = browser
        .pick_at(&page, rect.x + 1, rect.y + 1, 1)
        .await
        .expect("parent");
    assert_eq!(parent.tag, "main");

    let shot = browser
        .screenshot(&page, None, true)
        .await
        .expect("screenshot");
    assert!(shot.starts_with(b"\x89PNG"));

    // Popups, `noopener` or a `target=_blank` link, are closed before
    // they send a request.
    let snapshot = browser.snapshot(&page, None, None).await.expect("snapshot");
    for name in ["button \"Popup\"", "link \"Tab\""] {
        let target = snapshot
            .lines()
            .find(|l| l.contains(name))
            .and_then(|l| l.split("[ref=").nth(1))
            .map(|r| r.trim_end_matches(']').to_owned())
            .expect("a ref");
        let click = PageAction::Click {
            target,
            button: MouseButton::Left,
            double: false,
            modifiers: 0,
        };
        browser.act(&page, click).await.expect("click");
    }
    let opened = PageAction::WaitFor {
        text: Some("Opened".into()),
        text_gone: None,
        timeout: Duration::from_secs(5),
    };
    browser.act(&page, opened).await.expect("opened");
    // What is absent can only be waited for: a popup that ran would have
    // asked for its page by now.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let paths = served.lock().expect("paths").clone();
    assert!(
        !paths.iter().any(|p| p == "/popup" || p == "/tab"),
        "{paths:?}"
    );

    // A cross-site frame that navigates itself is asked about again:
    // allowed once, refused the second time, so `/next` never loads.
    let other_origin = format!("http://localhost:{other}");
    *sink.once.lock().expect("once") = Some(other_origin.clone());
    let host = PageAction::Navigate {
        url: format!("{url}host"),
    };
    browser.act(&page, host).await.expect("host");
    let asked = |sink: &Sink| {
        let asked = sink.asked.lock().expect("asked");
        asked.iter().filter(|o| **o == other_origin).count()
    };
    until("second ask for the frame", || asked(&sink) >= 2).await;
    let paths = other_served.lock().expect("paths").clone();
    assert_eq!(paths, ["/inner"]);
    browser.end(&session);
    eprintln!(
        "{} frames; all done in {:?}",
        sink.frames.lock().expect("frames").len(),
        started.elapsed()
    );
}

const MORE: &str = r#"<!doctype html><title>More</title>
<select aria-label="City" onchange="out.textContent = 'City ' + this.value">
<option value="k">Kyiv</option><option value="l">Lviv</option></select>
<button onmouseover="this.textContent = 'Hovered'">Menu</button>
<button ontouchstart="this.textContent = 'Touched'">Tap</button>
<button onclick="out.textContent = 'w' + screen.width + ' t' + navigator.maxTouchPoints">Size</button>
<button onclick="fetch('/api/items').then(async (r) => { out.textContent = 'got ' + r.status + ' ' + (await r.text()) })">Load</button>
<p id="out"></p>
<h1>Shop</h1><h3>Deals</h3>
<img src="data:image/gif;base64,R0lGODlhAQABAAAAACw=" width="10" height="10">
<button><svg width="10" height="10"></svg></button>
<input name="q">
<p style="color:#bbb;background:#fff">Faint</p>
<img alt="" src="data:image/gif;base64,R0lGODlhAQABAAAAACw=" width="10" height="10">
<a href="/"><svg role="img" aria-label="Home" width="10" height="10"></svg></a>
<label>Name <input name="n"></label>
<button disabled style="color:#ccc;background:#fff">Off</button>
<input type="submit" value="Go"><input type="reset">
<div style="position:relative;height:40px"><div style="position:absolute;inset:0;background:#000"></div><p style="position:relative;color:#fff;margin:0">On dark</p></div>
<p id="long-id-to-cut-near-the-end-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx&#x1F600;&#x1F600;" style="color:#ddd">Smile &#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;&#x1F600;</p>
<script>performance.mark("first-contentful-paint", { startTime: 1e300 });</script>"#;

/// The ref of the first snapshot line that holds `what`.
fn ref_of(snapshot: &str, what: &str) -> String {
    snapshot
        .lines()
        .find(|l| l.contains(what))
        .and_then(|l| l.split("[ref=").nth(1))
        .map(|r| r.trim_end_matches(']').to_owned())
        .unwrap_or_else(|| panic!("no {what} in {snapshot}"))
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs the real Chromium: just browser-live"]
async fn the_real_chromium_hovers_taps_chooses_points_and_sizes() {
    let chromium = std::env::var_os("OVRA_BROWSER_LIVE").filter(|p| !p.is_empty());
    let browser = ChromiumBrowser::new(Arc::new(PassThrough), chromium.map(Into::into));
    let profile = SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_services::ProfileKind::Browser,
        agent_state: None,
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: std::env::temp_dir(),
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network: ProfileNetwork::Blocked,
    };
    let (port, _) = serve(|_| MORE.to_owned());
    let sink: Arc<dyn BrowserSink> = Arc::new(Sink::default());
    let url = format!("http://127.0.0.1:{port}/");
    let session = SessionId("more".into());
    let page = browser
        .open(session.clone(), profile, url, None, sink)
        .await
        .expect("open")
        .id;
    let shows = |text: &str| PageAction::WaitFor {
        text: Some(text.into()),
        text_gone: None,
        timeout: Duration::from_secs(5),
    };
    let phone = ovra_services::Viewport::named("phone").expect("phone");
    browser
        .act(&page, PageAction::Emulate(phone))
        .await
        .expect("emulate");
    let snapshot = browser.snapshot(&page, None, None).await.expect("snapshot");
    let (city, menu, tap) = (
        ref_of(&snapshot, "combobox \"City\""),
        ref_of(&snapshot, "button \"Menu\""),
        ref_of(&snapshot, "button \"Tap\""),
    );
    let select = PageAction::Select {
        target: city.clone(),
        values: vec!["Lviv".into()],
    };
    browser.act(&page, select).await.expect("select");
    browser.act(&page, shows("City l")).await.expect("chosen");
    let missing = PageAction::Select {
        target: city,
        values: vec!["Odesa".into()],
    };
    let refused = browser.act(&page, missing).await.err().map(|e| e.message);
    assert!(refused.is_some_and(|m| m.contains("Odesa")));

    for (action, text) in [
        (
            PageAction::Hover {
                target: menu.clone(),
            },
            "Hovered",
        ),
        (PageAction::Tap { target: tap }, "Touched"),
    ] {
        browser.act(&page, action).await.expect(text);
        browser.act(&page, shows(text)).await.expect(text);
    }

    let point = PageAction::Point {
        target: Some(menu),
        note: "Here".into(),
    };
    browser.act(&page, point).await.expect("point");
    let shot = browser.screenshot(&page, None, false).await.expect("shot");
    assert!(shot.starts_with(b"\x89PNG"));
    let unpoint = PageAction::Point {
        target: None,
        note: String::new(),
    };
    browser.act(&page, unpoint).await.expect("unpoint");

    let snapshot = browser.snapshot(&page, None, None).await.expect("again");
    let size = PageAction::Click {
        target: ref_of(&snapshot, "button \"Size\""),
        button: MouseButton::Left,
        double: false,
        modifiers: 0,
    };
    browser.act(&page, size).await.expect("size");
    browser.act(&page, shows("w390 t5")).await.expect("a phone");
    let route = ovra_services::Route {
        url: "*/api/*".into(),
        status: 500,
        content_type: "text/plain".into(),
        body: "down".into(),
    };
    browser.route(&page, vec![route]).await.expect("route");
    let load = |snapshot: &str| PageAction::Click {
        target: ref_of(snapshot, "button \"Load\""),
        button: MouseButton::Left,
        double: false,
        modifiers: 0,
    };
    let snapshot = browser.snapshot(&page, None, None).await.expect("load");
    browser.act(&page, load(&snapshot)).await.expect("click");
    browser
        .act(&page, shows("got 500 down"))
        .await
        .expect("routed");
    // Documents still go through the sink, and without routes fetch goes on.
    browser.route(&page, Vec::new()).await.expect("unroute");
    browser
        .act(&page, PageAction::Reload)
        .await
        .expect("reload");
    let snapshot = browser.snapshot(&page, None, None).await.expect("again");
    browser.act(&page, load(&snapshot)).await.expect("click");
    browser.act(&page, shows("got 200")).await.expect("served");
    let found = browser.audit(&page).await.expect("audit");
    let mut rules: Vec<&str> = found.iter().map(|f| f.rule.as_str()).collect();
    rules.dedup();
    // Cut by characters: no half emoji, so the answer parses at all.
    assert!(
        found
            .iter()
            .any(|f| f.text.starts_with("1.") && f.text.contains("Smile")),
        "{found:?}"
    );
    assert!(
        found
            .iter()
            .all(|f| !f.text.contains("Off") && !f.text.contains("On dark")),
        "{found:?}"
    );
    assert_eq!(
        rules,
        [
            "html-lang",
            "image-alt",
            "control-name",
            "form-label",
            "heading-order",
            "color-contrast"
        ],
        "{found:?}"
    );
    let measured = browser.metrics(&page).await.expect("metrics");
    assert!(measured.dom_nodes > 5, "{measured:?}");
    assert!(
        measured.ttfb_ms.is_some() && measured.load_ms.is_some(),
        "{measured:?}"
    );
    assert!(
        measured.js_heap_bytes.is_some_and(|b| b > 0),
        "{measured:?}"
    );
    browser.end(&session);
}

/// A page that posts to its own server, keeps something in each storage
/// and says its theme, language, zone and network.
const DATA: &str = r#"<!doctype html><title>Data</title><body><p id="out">-</p><script>
document.cookie = "theme=dark; path=/";
localStorage.setItem("cart", "[1]");
sessionStorage.setItem("step", "2");
const open = indexedDB.open("shop", 1);
open.onupgradeneeded = () => open.result.createObjectStore("items");
open.onsuccess = () => { const tx = open.result.transaction("items", "readwrite"); tx.objectStore("items").put("milk", 1); };
fetch("/api", { method: "POST", headers: { "X-Auth-Token": "t0ken" }, body: "{\"a\":1}" })
  .then((r) => r.text()).then((t) => { document.title = "Posted " + t; });
</script></body>"#;

const SAYS: &str = "JSON.stringify([matchMedia('(prefers-color-scheme: dark)').matches, matchMedia('(prefers-reduced-motion: reduce)').matches, Intl.DateTimeFormat().resolvedOptions().timeZone, new Intl.NumberFormat().resolvedOptions().locale, navigator.onLine])";

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs the real Chromium: just browser-live"]
async fn the_real_chromium_answers_requests_conditions_and_storage() {
    use ovra_services::{ColorScheme, Conditions, StorageKind, StorageOp, Throttle};
    let chromium = std::env::var_os("OVRA_BROWSER_LIVE").filter(|p| !p.is_empty());
    let browser = ChromiumBrowser::new(Arc::new(PassThrough), chromium.map(Into::into));
    let profile = SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_services::ProfileKind::Browser,
        agent_state: None,
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: std::env::temp_dir(),
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network: ProfileNetwork::Blocked,
    };
    let (port, _) = serve(|path| {
        if path == "/api" {
            "ok".to_owned()
        } else {
            DATA.to_owned()
        }
    });
    let sink: Arc<dyn BrowserSink> = Arc::new(Sink::default());
    let url = format!("http://127.0.0.1:{port}/");
    let page = browser
        .open(SessionId("data".into()), profile, url.clone(), None, sink)
        .await
        .expect("open")
        .id;
    let posted = PageAction::WaitFor {
        text: None,
        text_gone: None,
        timeout: Duration::from_secs(1),
    };
    browser.act(&page, posted).await.expect("settle");
    let mut post = None;
    for _ in 0..250 {
        let listed = browser.network(&page, 0, 50).expect("network");
        let answered = listed
            .iter()
            .find(|e| e.method == "POST" && e.status.is_some());
        if let Some(e) = answered
            && let Ok(found) = browser.request(&page, e.n, true).await
            && found.response_body.is_some()
        {
            post = Some(found);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let post = post.expect("the POST, answered");
    assert_eq!(
        post.request_body.as_ref().map(|b| b.text.as_str()),
        Some("{\"a\":1}")
    );
    assert_eq!(
        post.response_body.as_ref().map(|b| b.text.as_str()),
        Some("ok")
    );
    assert_eq!(post.sender, url);
    assert!(
        post.request_headers
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case("x-auth-token")),
        "{:?}",
        post.request_headers
    );
    assert!(
        post.took_ms.is_some() && post.started_ms.is_some(),
        "{post:?}"
    );

    let slow = Conditions {
        network: Some(Throttle::Offline),
        cpu: Some(2),
        color_scheme: Some(ColorScheme::Dark),
        reduced_motion: true,
        locale: Some("de-DE".into()),
        timezone: Some("Asia/Tokyo".into()),
        geolocation: Some((50.45, 30.52)),
    };
    browser.conditions(&page, slow).await.expect("conditions");
    let says = browser
        .eval(&page, format!("return {SAYS}"))
        .await
        .expect("says");
    assert_eq!(says, r#""[true,true,\"Asia/Tokyo\",\"de-DE\",false]""#);
    browser
        .conditions(&page, Conditions::default())
        .await
        .expect("ended");
    let own = browser
        .eval(&page, format!("return {SAYS}"))
        .await
        .expect("says");
    assert!(
        own.ends_with(r#"true]""#) && !own.contains("Asia/Tokyo"),
        "{own}"
    );

    let get = |kind, key: Option<&str>| StorageOp::Get {
        kind,
        key: key.map(Into::into),
    };
    let cookies = browser
        .storage(&page, get(StorageKind::Cookies, None))
        .await
        .expect("cookies");
    assert!(
        cookies.contains(r#""name":"theme""#) && cookies.contains(r#""value":"dark""#),
        "{cookies}"
    );
    let local = browser
        .storage(&page, get(StorageKind::LocalStorage, None))
        .await
        .expect("local");
    assert_eq!(local, r#"{"cart":"[1]"}"#);
    let session = browser
        .storage(&page, get(StorageKind::SessionStorage, Some("step")))
        .await;
    assert_eq!(session.expect("session"), r#"{"step":"2"}"#);
    let dbs = browser
        .storage(&page, get(StorageKind::Indexeddb, None))
        .await
        .expect("dbs");
    assert_eq!(dbs, r#"{"shop":["items"]}"#);
    let items = browser
        .storage(&page, get(StorageKind::Indexeddb, Some("shop/items")))
        .await
        .expect("items");
    assert!(items.contains("milk"), "{items}");
    let workers = browser
        .storage(&page, get(StorageKind::ServiceWorkers, None))
        .await;
    assert_eq!(workers.expect("workers"), "[]");
    let set = StorageOp::Set {
        kind: StorageKind::Cookies,
        key: "k".into(),
        value: "v".into(),
    };
    browser.storage(&page, set).await.expect("set cookie");
    let cookie = browser
        .eval(&page, "return document.cookie".into())
        .await
        .expect("cookie");
    assert!(cookie.contains("k=v"), "{cookie}");
    for kind in [
        StorageKind::Cookies,
        StorageKind::LocalStorage,
        StorageKind::Indexeddb,
    ] {
        browser
            .storage(&page, StorageOp::Clear { kind })
            .await
            .expect("clear");
    }
    let empty = browser
        .storage(&page, get(StorageKind::Cookies, None))
        .await
        .expect("cookies");
    assert_eq!(empty, "[]");
    let local = browser
        .storage(&page, get(StorageKind::LocalStorage, None))
        .await
        .expect("local");
    assert_eq!(local, "{}");
    browser.end(&SessionId("data".into()));
}

/// A bundle whose source map says it came from `src/cart.ts`: the throw
/// on its line 2 is line 41 of the original.
const BUNDLE: &str = "function add() {\n  throw new Error('no cart');\n}\nsetTimeout(add, 10);\n//# sourceMappingURL=app.js.map\n";
const BUNDLE_MAP: &str = r#"{"version":3,"sources":["../src/cart.ts"],"mappings":"AAAA;AAwCI"}"#;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs the real Chromium: just browser-live"]
async fn the_real_chromium_maps_an_errors_stack_to_the_source() {
    let chromium = std::env::var_os("OVRA_BROWSER_LIVE").filter(|p| !p.is_empty());
    let browser = ChromiumBrowser::new(Arc::new(PassThrough), chromium.map(Into::into));
    let profile = SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_services::ProfileKind::Browser,
        agent_state: None,
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: std::env::temp_dir(),
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network: ProfileNetwork::Blocked,
    };
    let (port, _) = serve(|path| match path {
        "/assets/app.js" => BUNDLE.to_owned(),
        "/assets/app.js.map" => BUNDLE_MAP.to_owned(),
        _ => r#"<!doctype html><title>Stack</title><script src="/assets/app.js"></script>"#
            .to_owned(),
    });
    let sink: Arc<dyn BrowserSink> = Arc::new(Sink::default());
    let session = SessionId("stack".into());
    let page = browser
        .open(
            session.clone(),
            profile,
            format!("http://127.0.0.1:{port}/"),
            None,
            sink,
        )
        .await
        .expect("open")
        .id;
    let mut found = None;
    for _ in 0..250 {
        let logged = browser.console(&page, 0, 10).expect("console");
        if let Some(e) = logged
            .iter()
            .find(|e| e.stack.first().is_some_and(|f| f.source.is_some()))
        {
            found = Some(e.clone());
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let error = found.expect("an error mapped to its source");
    let top = &error.stack[0];
    assert_eq!((top.function.as_str(), top.line), ("add", 2), "{top:?}");
    let source = top.source.as_ref().expect("source");
    assert_eq!((source.path.as_str(), source.line), ("src/cart.ts", 41));
    browser.end(&session);
}

/// A page that keeps one function busy and keeps what it makes.
const BUSY: &str = r#"<!doctype html><title>Busy</title><script>
window.kept = [];
function spin() {
  const end = performance.now() + 40;
  let x = 0;
  while (performance.now() < end) { x += Math.sqrt(x + 1); }
  window.kept.push(new Array(20000).fill(x));
  setTimeout(spin, 5);
}
spin();
</script>"#;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs the real Chromium: just browser-live"]
async fn the_real_chromium_profiles_where_time_and_memory_go() {
    let chromium = std::env::var_os("OVRA_BROWSER_LIVE").filter(|p| !p.is_empty());
    let browser = ChromiumBrowser::new(Arc::new(PassThrough), chromium.map(Into::into));
    let profile = SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_services::ProfileKind::Browser,
        agent_state: None,
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: std::env::temp_dir(),
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network: ProfileNetwork::Blocked,
    };
    let (port, _) = serve(|_| BUSY.to_owned());
    let sink: Arc<dyn BrowserSink> = Arc::new(Sink::default());
    let session = SessionId("profile".into());
    let page = browser
        .open(
            session.clone(),
            profile,
            format!("http://127.0.0.1:{port}/"),
            None,
            sink,
        )
        .await
        .expect("open")
        .id;
    let cpu = browser
        .profile(&page, Profiling::Cpu, 1)
        .await
        .expect("cpu");
    let spin = cpu.top.iter().find(|l| l.function == "spin");
    assert!(spin.is_some_and(|l| l.own >= 300), "{cpu:?}");
    let heap = browser
        .profile(&page, Profiling::Heap, 1)
        .await
        .expect("heap");
    let (used, total) = heap.heap.expect("heap size");
    assert!(used > 0 && total >= used, "{heap:?}");
    assert!(
        heap.top.iter().any(|l| l.function == "spin" && l.own > 0),
        "{heap:?}"
    );
    browser.end(&session);
}

/// What React, Vue 3 and Svelte leave on DOM nodes, made by hand: a
/// React root `App > Cart(items)`, a Vue app `Shop > Basket`, a Svelte
/// `Page.svelte` holding `Row.svelte`.
const FRAMEWORKS: &str = r#"<!doctype html><title>Parts</title>
<div id="react"><p id="cart"></p></div><div id="vue"></div>
<main id="page"><span id="row"></span></main>
<script>
function App() {}
function Cart() {}
const root = { tag: 3, type: null };
const app = { type: App, memoizedProps: {}, return: root, _debugSource: { fileName: "src/App.tsx", lineNumber: 3 } };
const cart = { type: Cart, memoizedProps: { items: [1, 2], onPay: function pay() {} }, return: app };
// Hostile: a sibling loop, a getter that throws, a name that is no string.
const odd = { type: { displayName: 7, render: function Odd() {} }, return: app };
odd.sibling = odd;
Object.defineProperty(odd, "memoizedProps", { get() { throw new Error("no"); } });
cart.sibling = odd;
const host = { type: "p", return: cart };
root.child = app; app.child = cart; cart.child = host;
document.getElementById("cart")["__reactFiber$abc"] = host;
const basket = { type: { __name: "Basket", __file: "/w/src/Basket.vue" }, props: { total: 3 }, subTree: { children: "x" } };
const shop = { type: { name: "Shop" }, props: {}, subTree: { children: [{ component: basket }] } };
document.getElementById("vue").__vue_app__ = { _instance: { vnode: { component: shop } } };
document.getElementById("page").__svelte_meta = { loc: { file: "src/Page.svelte", line: 1, column: 0 } };
document.getElementById("row").__svelte_meta = { loc: { file: "src/Row.svelte", line: 2, column: 0 } };
</script>"#;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs the real Chromium: just browser-live"]
async fn the_real_chromium_reads_react_vue_and_svelte_components() {
    let chromium = std::env::var_os("OVRA_BROWSER_LIVE").filter(|p| !p.is_empty());
    let browser = ChromiumBrowser::new(Arc::new(PassThrough), chromium.map(Into::into));
    let profile = SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_services::ProfileKind::Browser,
        agent_state: None,
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: std::env::temp_dir(),
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network: ProfileNetwork::Blocked,
    };
    let (port, _) = serve(|_| FRAMEWORKS.to_owned());
    let sink: Arc<dyn BrowserSink> = Arc::new(Sink::default());
    let session = SessionId("parts".into());
    let page = browser
        .open(
            session.clone(),
            profile,
            format!("http://127.0.0.1:{port}/"),
            None,
            sink,
        )
        .await
        .expect("open")
        .id;
    let script = include_str!("../../core/src/browser/components.js");
    let read = |query: &str| format!("{script}\nreturn components({query:?}, 30);");
    let all = browser.eval(&page, read("")).await.expect("all");
    let all: String = serde_json::from_str(&all).expect("a string");
    assert_eq!(
        all,
        "react, vue, svelte\nApp (src/App.tsx:3)\n  Cart {items: [2], onPay: fn pay}\n  Odd\nShop\n  Basket (/w/src/Basket.vue) {total: 3}\nPage (src/Page.svelte:1)\n  Row (src/Row.svelte:2)"
    );
    let cart = browser.eval(&page, read("cart")).await.expect("cart");
    let cart: String = serde_json::from_str(&cart).expect("a string");
    assert_eq!(
        cart,
        "react, vue, svelte\nApp > Cart {items: [2], onPay: fn pay}"
    );
    browser.end(&session);
}

/// A page made to break the component reader: a primitive `return`, a
/// line number that is a Symbol, a Vue 2 root with 30,000 descendants and a
/// React chain 60 components deep.
const HOSTILE_PARTS: &str = r#"<!doctype html><title>Hostile</title>
<i id="a"></i><b id="vue2"></b><u id="deep"></u>
<script>
function Lone() {}
document.getElementById("a")["__reactFiber$x"] = { type: Lone, return: 1, _debugSource: { fileName: "a.tsx", lineNumber: Symbol("n") } };
const kids = [];
for (let g = 0; g < 30; g++) {
  const items = [];
  for (let i = 0; i < 1000; i++) items.push({ $options: { name: "Item" }, $props: { i }, $children: [] });
  kids.push({ $options: { name: "Group" }, $children: items });
}
document.getElementById("vue2").__vue__ = { $options: { name: "List" }, $children: kids };
const head = { tag: 3 };
let at = head;
for (let i = 0; i < 60; i++) {
  const next = { type: { displayName: `Layer${i}` }, return: at };
  at.child = next;
  at = next;
}
const leaf = { type: { displayName: "Needle" }, return: at, memoizedProps: { x: 1 } };
at.child = leaf;
document.getElementById("deep")["__reactFiber$y"] = leaf;
// Names that cost more as JSON than they look: CJK, control characters,
// and an emoji where a cut falls.
const wide = { $options: { name: "\u5168".repeat(70) + "\u0001\u0002" }, $props: { s: "a".repeat(35) + "\ud83d\ude00tail" }, $children: [] };
kids.unshift({ $options: { name: "Wide" }, $children: Array.from({ length: 900 }, () => ({ ...wide })) });
const lone = { $options: { name: "\udc00".repeat(80) }, $children: [] };
kids.unshift({ $options: { name: "Lone halves" }, $children: Array.from({ length: 100 }, () => ({ ...lone })) });
</script>"#;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs the real Chromium: just browser-live"]
async fn the_real_chromium_component_reader_holds_against_a_hostile_page() {
    let chromium = std::env::var_os("OVRA_BROWSER_LIVE").filter(|p| !p.is_empty());
    let browser = ChromiumBrowser::new(Arc::new(PassThrough), chromium.map(Into::into));
    let profile = SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_services::ProfileKind::Browser,
        agent_state: None,
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: std::env::temp_dir(),
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network: ProfileNetwork::Blocked,
    };
    let (port, _) = serve(|_| HOSTILE_PARTS.to_owned());
    let sink: Arc<dyn BrowserSink> = Arc::new(Sink::default());
    let session = SessionId("hostile".into());
    let page = browser
        .open(
            session.clone(),
            profile,
            format!("http://127.0.0.1:{port}/"),
            None,
            sink,
        )
        .await
        .expect("open")
        .id;
    let script = include_str!("../../core/src/browser/components.js");
    let read =
        |query: &str, depth: u32| format!("{script}\nreturn components({query:?}, {depth});");
    let all = browser.eval(&page, read("", 100)).await.expect("all");
    assert!(all.len() < 50_000, "{} bytes", all.len());
    let all: String = serde_json::from_str(&all).expect("whole JSON");
    assert!(all.starts_with("react, vue\nLone (a.tsx:)"), "{all}");
    assert!(
        all.ends_with("\n(cut: too many components)"),
        "{}",
        all.chars().rev().take(200).collect::<String>()
    );
    assert!(all.contains("aa...") && !all.contains("a\u{FFFD}") && !all.contains('\u{1}'));
    let needle = browser
        .eval(&page, read("needle", 100))
        .await
        .expect("needle");
    let needle: String = serde_json::from_str(&needle).expect("whole JSON");
    let line = needle.lines().nth(1).unwrap_or_default();
    assert!(
        line.starts_with("...") && line.ends_with("Layer59 > Needle {x: 1}"),
        "{line}"
    );
    browser.end(&session);
}

const SIGN_IN: &str = r#"<!doctype html><title>Sign in</title>
<form id="f" aria-label="Sign in"><input aria-label="Email">
<input aria-label="Old" type="password" value="attr&quot;secret">
<input aria-label="New" type="password">
<button type="button" onclick="this.textContent = 'Sent'; document.getElementById('f').append(Object.assign(document.createElement('p'), {textContent: 'Check your mail'}))">Send</button></form>"#;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs the real Chromium: just browser-live"]
async fn the_real_chromium_keeps_refs_answers_changes_and_masks_passwords() {
    let chromium = std::env::var_os("OVRA_BROWSER_LIVE").filter(|p| !p.is_empty());
    let browser = ChromiumBrowser::new(Arc::new(PassThrough), chromium.map(Into::into));
    let profile = SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_services::ProfileKind::Browser,
        agent_state: None,
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: std::env::temp_dir(),
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network: ProfileNetwork::Blocked,
    };
    let (port, _) = serve(|_| SIGN_IN.to_owned());
    let sink: Arc<dyn BrowserSink> = Arc::new(Sink::default());
    let page = browser
        .open(
            SessionId("live-refs".into()),
            profile,
            format!("http://127.0.0.1:{port}/"),
            Some((800, 600)),
            sink,
        )
        .await
        .expect("open")
        .id;
    let tree = browser.snapshot(&page, None, None).await.expect("snapshot");
    let new = ref_of(&tree, "\"New\"");
    let typing = PageAction::Type {
        target: new.clone(),
        text: "hunter2".into(),
        submit: false,
    };
    browser.act(&page, typing).await.expect("type");
    let send = ref_of(&tree, "button \"Send\"");
    let click = PageAction::Click {
        target: send.clone(),
        button: MouseButton::Left,
        double: false,
        modifiers: 0,
    };
    browser.act(&page, click).await.expect("click");
    let changes = browser
        .changes(&page)
        .await
        .expect("changes")
        .expect("a tree to compare with");
    eprintln!("{changes}");
    assert!(
        changes.contains(&format!("~ - button \"Sent\" [ref={send}]")),
        "{changes}"
    );
    assert!(changes.contains("Check your mail"), "{changes}");
    assert!(
        changes.contains(&format!(
            "textbox \"New\" [value=\"(password, filled)\"] [ref={new}]"
        )),
        "{changes}"
    );
    let tree = browser.snapshot(&page, None, None).await.expect("again");
    assert_eq!(ref_of(&tree, "button \"Sent\""), send, "the same ref");
    for read in [&tree, &changes] {
        assert!(
            !read.contains('\u{2022}') && !read.contains("hunter2") && !read.contains("secret"),
            "{read}"
        );
    }
    let old = ref_of(&tree, "\"Old\"");
    let form = ref_of(&tree, "form \"Sign in\"");
    for target in [old, form] {
        let found = browser
            .inspect(&page, ElementRef::Ref(target))
            .await
            .expect("inspect");
        let shown = format!("{:?}", found.element);
        assert!(
            !shown.contains("secret") && !shown.contains("hunter2"),
            "{shown}"
        );
        assert!(shown.contains("(password, filled)"), "{shown}");
    }
    browser.end(&SessionId("live-refs".into()));
}
