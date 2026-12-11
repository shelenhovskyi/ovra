//! The agent's browser.

use super::*;
use crate::protocol::agents::SessionId;
use crate::protocol::browser::{
    BrowserRefusal, FrameMetadata, InputEvent, MouseButton, PageId, PageInfo, Pick,
};
use crate::protocol::{ErrorCode, ProtocolError};
use serde::{Deserialize, Serialize};
use std::fmt::Debug;
use std::sync::Arc;
use std::time::Duration;

/// What a filled password field's value reads as, wherever an agent reads
/// a screen (browser tree, inspect, picks, simulator): never the password,
/// nor its length.
pub const FILLED_PASSWORD: &str = "(password, filled)";

/// Whether a value or text is a password as accessibility reads it out:
/// bullets only (U+2022 or U+25CF), as many as it has characters.
pub fn masked_by_bullets(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c == '\u{2022}' || c == '\u{25CF}')
}

/// How a session's browser reports to the core.
pub trait BrowserSink: Send + Sync + Debug {
    /// A screencast frame (JPEG, base64), while the page's screencast is on.
    fn frame(&self, page: &PageId, jpeg: String, metadata: FrameMetadata);
    /// A page opened, navigated or changed its title.
    fn page(&self, info: PageInfo);
    /// A page closed, by itself, by `close` or with its browser.
    fn closed(&self, page: &PageId);
    /// Whether the page may load `origin` (`scheme://host[:port]`), asked
    /// before a navigation to an origin that is not a granted server.
    fn navigation(&self, page: &PageId, origin: String) -> BoxFuture<'_, bool>;
}

/// Where an element of a page is and what it is called, for the person
/// watching the agent (`browser.acting`): its middle in CSS pixels of the
/// viewport, and its accessible name, or its role without one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    pub x: i32,
    pub y: i32,
    pub name: String,
}

/// What an agent does on a page. `target` is a ref of the page's latest
/// [`Browser::snapshot`] (`e12`, `f2e7`); an older ref fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageAction {
    Navigate {
        url: String,
    },
    Back,
    Forward,
    Reload,
    Click {
        target: String,
        button: MouseButton,
        double: bool,
        /// Alt 1, Ctrl 2, Meta 4, Shift 8.
        modifiers: u8,
    },
    Type {
        target: String,
        text: String,
        submit: bool,
    },
    Press {
        key: String,
    },
    /// Until `text` shows and `text_gone` is gone, or `timeout`.
    WaitFor {
        text: Option<String>,
        text_gone: Option<String>,
        timeout: Duration,
    },
    /// The pointer over the element, without a press.
    Hover {
        target: String,
    },
    /// A finger's tap, as a phone sends it: touchstart, then touchend.
    Tap {
        target: String,
    },
    /// The wheel over the element, or over the middle of the page.
    Scroll {
        target: Option<String>,
        dx: i32,
        dy: i32,
    },
    /// Press on `from`, move to `to`, release.
    Drag {
        from: String,
        to: String,
    },
    /// The options of a `<select>` whose value or text is one of `values`.
    Select {
        target: String,
        values: Vec<String>,
    },
    /// Outlines the element with `note` beside it, for the person watching
    /// the page, until the page is touched; `None` takes it away.
    Point {
        target: Option<String>,
        note: String,
    },
    /// Sizes the viewport as a device does.
    Emulate(Viewport),
}

/// A viewport: its size in CSS pixels, its pixel ratio, and whether it is
/// a phone's or a tablet's (mobile layout and touch).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
    pub scale: u8,
    pub mobile: bool,
}

impl Viewport {
    /// The named preset: `phone`, `tablet` or `desktop`.
    pub fn named(name: &str) -> Option<Self> {
        let (width, height, scale, mobile) = match name {
            "phone" => (390, 844, 2, true),
            "tablet" => (820, 1180, 2, true),
            "desktop" => (1280, 800, 1, false),
            _ => return None,
        };
        Some(Self {
            width,
            height,
            scale,
            mobile,
        })
    }
}

/// An element: a snapshot ref or a pick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElementRef {
    Ref(String),
    Pick(String),
}

/// An accessibility problem `audit` found: the rule it breaks, where
/// (a short CSS path) and the element's text, both from the page.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AuditFinding {
    pub rule: String,
    pub element: String,
    #[serde(default)]
    pub text: String,
}

/// One console message, numbered from 1 per page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleEntry {
    pub n: u64,
    /// `log`, `info`, `warning`, `error` or `debug`.
    pub level: String,
    pub text: String,
    /// Where it was logged or thrown, innermost first; for errors and
    /// warnings only.
    pub stack: Vec<crate::protocol::browser::StackFrame>,
}

/// One request the page made, numbered from 1 per page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkEntry {
    pub n: u64,
    pub method: String,
    pub url: String,
    /// `None` while it runs or when it failed.
    pub status: Option<u16>,
    /// Why it failed (refused by the netproxy, for example).
    pub error: Option<String>,
}

/// What `inspect` finds: the element as a pick (without a note) and a
/// cropped PNG of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inspected {
    pub element: Pick,
    pub png: Vec<u8>,
}

/// A made-up answer for the page's `fetch` and XHR requests whose URL
/// matches `url` (`*` matches anything): the page sees `status` and `body`
/// without the request leaving the browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub url: String,
    pub status: u16,
    pub content_type: String,
    pub body: String,
}

/// How fast a page loaded and how heavy it is, as the browser measured it:
/// numbers only, read in Ovra's isolated world. Times are milliseconds
/// from the navigation's start; `None` where the page has none yet.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PageMetrics {
    /// Time to first byte.
    pub ttfb_ms: Option<u64>,
    /// First contentful paint.
    pub fcp_ms: Option<u64>,
    /// Largest contentful paint.
    pub lcp_ms: Option<u64>,
    pub dom_content_loaded_ms: Option<u64>,
    pub load_ms: Option<u64>,
    /// Cumulative layout shift, without shifts right after input.
    pub cls: Option<f64>,
    /// Animation frames longer than 50 ms, and the time they blocked input.
    pub long_frames: u64,
    pub blocking_ms: u64,
    /// Requests the page made, and the bytes they and the page took.
    pub requests: u64,
    pub transfer_bytes: u64,
    pub dom_nodes: u64,
    pub js_heap_bytes: Option<u64>,
}

/// A request body or an answer's body, as `browser_request` gets it:
/// text up to the service's cap, and the whole size in bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Body {
    /// Empty for a binary body.
    pub text: String,
    pub bytes: u64,
    pub binary: bool,
    /// Whether `text` stops short of the whole body.
    pub cut: bool,
}

/// One request in full (`browser_request`, `browser_har`): what `network`
/// lists, with its headers and, when asked for, its bodies. Headers come
/// as the browser saw them; the core hides credentials before an agent
/// sees them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestDetail {
    pub entry: NetworkEntry,
    /// CDP's resource type: `Document`, `XHR`, `Fetch`, `Script`, ...
    pub resource: String,
    /// The URL of the document that sent it, which may be another origin
    /// than the page's now.
    pub sender: String,
    pub request_headers: Vec<(String, String)>,
    pub response_headers: Vec<(String, String)>,
    pub mime_type: String,
    /// When it started, in milliseconds since the Unix epoch, and how long
    /// it took until its answer finished.
    pub started_ms: Option<u64>,
    pub took_ms: Option<u64>,
    pub request_body: Option<Body>,
    /// `None` when not asked for, still loading, or no longer kept.
    pub response_body: Option<Body>,
}

/// A network the page seems to be on (`browser_conditions`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Throttle {
    Offline,
    #[serde(rename = "slow_3g")]
    Slow3g,
    #[serde(rename = "fast_3g")]
    Fast3g,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorScheme {
    Light,
    Dark,
}

/// What a page is made to believe about its world: each `None` or `false`
/// is the browser's own. Setting conditions replaces all earlier ones.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Conditions {
    pub network: Option<Throttle>,
    /// How many times slower the CPU runs, 2 to 20.
    pub cpu: Option<u8>,
    pub color_scheme: Option<ColorScheme>,
    pub reduced_motion: bool,
    /// A BCP 47 tag such as `de-DE`.
    pub locale: Option<String>,
    /// An IANA name such as `Asia/Tokyo`.
    pub timezone: Option<String>,
    /// Latitude and longitude.
    pub geolocation: Option<(f64, f64)>,
}

impl Conditions {
    /// The short marks the person sees on Preview while they hold, in a
    /// fixed order; none for the browser's own world.
    pub fn labels(&self) -> Vec<String> {
        let mut labels = Vec::new();
        if let Some(network) = self.network {
            labels.push(
                match network {
                    Throttle::Offline => "Offline",
                    Throttle::Slow3g => "Slow 3G",
                    Throttle::Fast3g => "Fast 3G",
                }
                .to_owned(),
            );
        }
        if let Some(cpu) = self.cpu {
            labels.push(format!("CPU {cpu}x slower"));
        }
        match self.color_scheme {
            Some(ColorScheme::Dark) => labels.push("Dark".to_owned()),
            Some(ColorScheme::Light) => labels.push("Light".to_owned()),
            None => {}
        }
        if self.reduced_motion {
            labels.push("Reduced motion".to_owned());
        }
        labels.extend(self.locale.clone());
        labels.extend(self.timezone.clone());
        if self.geolocation.is_some() {
            labels.push("Location".to_owned());
        }
        labels
    }
}

/// Where a page keeps data (`browser_storage`), for its own origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StorageKind {
    Cookies,
    LocalStorage,
    SessionStorage,
    Indexeddb,
    ServiceWorkers,
}

/// What `browser_storage` does. `key` names a cookie or a storage item;
/// for IndexedDB, `database/store` lists that store's first records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageOp {
    Get {
        kind: StorageKind,
        key: Option<String>,
    },
    Set {
        kind: StorageKind,
        key: String,
        value: String,
    },
    Clear {
        kind: StorageKind,
    },
}

/// What `browser_profile` measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profiling {
    /// Where the page's time went: values are milliseconds.
    Cpu,
    /// Where the page allocated what is still alive: values are bytes.
    Heap,
}

/// One function of a profile, with its own share and its share with
/// what it called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileLine {
    pub function: String,
    pub url: String,
    /// Line and column in `url`, from 1.
    pub line: u32,
    pub column: u32,
    /// Where that is in the original source, if the page has a map.
    pub source: Option<crate::protocol::browser::SourcePlace>,
    pub own: u64,
    pub total: u64,
}

/// A summary of a CPU or heap profile: the functions with the largest
/// own share first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub kind: Profiling,
    pub took_ms: u64,
    /// For a heap profile: the page's JavaScript heap, used and all.
    pub heap: Option<(u64, u64)>,
    pub top: Vec<ProfileLine>,
}

/// A Chromium per agent session, in the session's sandbox and driven over
/// a CDP pipe (ADR 0009; implemented by `ovra-browser`). Page content it
/// returns is untrusted; the core wraps it before an agent sees it.
pub trait Browser: Send + Sync + Debug {
    fn status(&self) -> SandboxStatus;
    /// Why `status` is unavailable, as a code the UI can act on; `None`
    /// while it is available.
    fn refusal(&self) -> Option<BrowserRefusal>;
    /// Opens a page at `url`, first starting the session's browser in
    /// `profile` with `sink` if it does not run. `size` is the viewport
    /// in CSS pixels. The core's `profile` holds only the session's
    /// netproxy: its `work_dir` is an empty placeholder that the service
    /// replaces with the browser's own fresh profile folder, and it lets
    /// the browser read and write nothing else.
    fn open(
        &self,
        session: SessionId,
        profile: SandboxProfile,
        url: String,
        size: Option<(u32, u32)>,
        sink: Arc<dyn BrowserSink>,
    ) -> BoxFuture<'_, Result<PageInfo>>;
    fn close(&self, page: &PageId) -> BoxFuture<'_, Result<()>>;
    /// Ends the session's browser and its pages. Does nothing without one.
    fn end(&self, session: &SessionId);
    /// The pid of the session's browser process while it runs, so its
    /// memory and CPU can be counted. Services that cannot tell say `None`.
    fn pid(&self, session: &SessionId) -> Option<u32> {
        let _ = session;
        None
    }
    /// Turns the page's screencast on or off.
    fn screencast(&self, page: &PageId, on: bool) -> Result<()>;
    /// The person's input, for a page they took over.
    fn input(&self, page: &PageId, event: InputEvent) -> BoxFuture<'_, Result<()>>;
    /// The accessibility tree as text, one line per element with its ref,
    /// below `target` if given and `depth` levels deep at most.
    fn snapshot(
        &self,
        page: &PageId,
        target: Option<String>,
        depth: Option<u32>,
    ) -> BoxFuture<'_, Result<String>>;
    fn act(&self, page: &PageId, action: PageAction) -> BoxFuture<'_, Result<()>>;
    /// What changed in `page`'s tree since it was last read whole
    /// (`snapshot` without target or depth) or last answered here, as
    /// lines in the snapshot's format; `None` with nothing to compare
    /// with. Services that cannot tell answer `None`.
    fn changes(&self, page: &PageId) -> BoxFuture<'_, Result<Option<String>>> {
        let _ = page;
        Box::pin(async { Ok(None) })
    }
    /// Where `target` (a ref of the latest snapshot) is now, and its name;
    /// scrolled into view first only when `scroll`, for a step that scrolls
    /// it anyway, so watching never changes what the page sees. Services
    /// that cannot tell refuse.
    fn locate(&self, page: &PageId, target: &str, scroll: bool) -> BoxFuture<'_, Result<Located>> {
        let _ = (page, target, scroll);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "cannot locate elements",
            ))
        })
    }
    /// Up to `limit` console messages numbered above `since`.
    fn console(&self, page: &PageId, since: u64, limit: usize) -> Result<Vec<ConsoleEntry>>;
    /// Up to `limit` requests numbered above `since`.
    fn network(&self, page: &PageId, since: u64, limit: usize) -> Result<Vec<NetworkEntry>>;
    /// A PNG of the viewport, the whole page, or one element.
    fn screenshot(
        &self,
        page: &PageId,
        target: Option<String>,
        full_page: bool,
    ) -> BoxFuture<'_, Result<Vec<u8>>>;
    /// The element at `x`, `y` (CSS pixels of the viewport), or its
    /// ancestor `up` levels above, with a new `pick_id`.
    fn pick_at(&self, page: &PageId, x: i32, y: i32, up: u32) -> BoxFuture<'_, Result<Pick>>;
    fn inspect(&self, page: &PageId, element: ElementRef) -> BoxFuture<'_, Result<Inspected>>;
    /// Answers the page's matching `fetch` and XHR requests from
    /// `routes`, the first that matches; an empty list ends it.
    fn route(&self, page: &PageId, routes: Vec<Route>) -> BoxFuture<'_, Result<()>> {
        let _ = (page, routes);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this browser answers no requests itself",
            ))
        })
    }
    /// The page's accessibility problems: missing names, labels and
    /// alt text, low contrast, skipped headings, no language or title.
    fn audit(&self, page: &PageId) -> BoxFuture<'_, Result<Vec<AuditFinding>>> {
        let _ = page;
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this browser audits no pages",
            ))
        })
    }
    /// How fast the page loaded and how heavy it is.
    fn metrics(&self, page: &PageId) -> BoxFuture<'_, Result<PageMetrics>> {
        let _ = page;
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this browser measures no pages",
            ))
        })
    }
    /// Request `n` of `page` (as `network` numbers it) with its headers,
    /// and its bodies when `bodies`.
    fn request(&self, page: &PageId, n: u64, bodies: bool) -> BoxFuture<'_, Result<RequestDetail>> {
        let _ = (page, n, bodies);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this browser keeps no requests",
            ))
        })
    }
    /// Makes `page` believe `conditions`, replacing earlier ones; its
    /// `PageInfo::conditions` says them from then on.
    fn conditions(&self, page: &PageId, conditions: Conditions) -> BoxFuture<'_, Result<()>> {
        let _ = (page, conditions);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this browser sets no conditions",
            ))
        })
    }
    /// Reads, sets or clears what `page`'s origin keeps; what it read, as
    /// JSON text from the page: for cookies an array of objects, each with
    /// `name` and `value` (the core hides values), else an object. Cookies
    /// are set for the page's own URL only.
    fn storage(&self, page: &PageId, op: StorageOp) -> BoxFuture<'_, Result<String>> {
        let _ = (page, op);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this browser keeps no storage",
            ))
        })
    }
    /// Profiles the page for `seconds`: where its time went, or where it
    /// allocated what is still alive.
    fn profile(
        &self,
        page: &PageId,
        kind: Profiling,
        seconds: u32,
    ) -> BoxFuture<'_, Result<Profile>> {
        let _ = (page, kind, seconds);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this browser makes no profiles",
            ))
        })
    }
    /// Runs `script` in the page's own world as the body of an async
    /// function; what it returns, as JSON text.
    fn eval(&self, page: &PageId, script: String) -> BoxFuture<'_, Result<String>> {
        let _ = (page, script);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this browser runs no scripts",
            ))
        })
    }
}

impl Browser for Unavailable {
    fn status(&self) -> SandboxStatus {
        DevServers::status(self)
    }
    fn refusal(&self) -> Option<BrowserRefusal> {
        Some(BrowserRefusal::NotSupported)
    }
    fn open(
        &self,
        _: SessionId,
        _: SandboxProfile,
        _: String,
        _: Option<(u32, u32)>,
        _: Arc<dyn BrowserSink>,
    ) -> BoxFuture<'_, Result<PageInfo>> {
        self.later()
    }
    fn close(&self, _: &PageId) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn end(&self, _: &SessionId) {}
    fn screencast(&self, _: &PageId, _: bool) -> Result<()> {
        self.err()
    }
    fn input(&self, _: &PageId, _: InputEvent) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn snapshot(
        &self,
        _: &PageId,
        _: Option<String>,
        _: Option<u32>,
    ) -> BoxFuture<'_, Result<String>> {
        self.later()
    }
    fn act(&self, _: &PageId, _: PageAction) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn console(&self, _: &PageId, _: u64, _: usize) -> Result<Vec<ConsoleEntry>> {
        self.err()
    }
    fn network(&self, _: &PageId, _: u64, _: usize) -> Result<Vec<NetworkEntry>> {
        self.err()
    }
    fn screenshot(&self, _: &PageId, _: Option<String>, _: bool) -> BoxFuture<'_, Result<Vec<u8>>> {
        self.later()
    }
    fn pick_at(&self, _: &PageId, _: i32, _: i32, _: u32) -> BoxFuture<'_, Result<Pick>> {
        self.later()
    }
    fn inspect(&self, _: &PageId, _: ElementRef) -> BoxFuture<'_, Result<Inspected>> {
        self.later()
    }
}
