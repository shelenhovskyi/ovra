//! `browser.*`: the agent browser the person watches, takes over and picks
//! elements in (`docs/specs/servers-and-browser.md`, ADR 0009).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::agents::SessionId;

/// Assigned by the browser service when a page opens.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PageId(pub String);

/// One open page of a session's browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageInfo {
    pub id: PageId,
    pub session: SessionId,
    pub url: String,
    pub title: String,
    /// What the agent made the page believe (`browser_conditions`), as
    /// short marks: `Slow 3G`, `Dark`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<String>,
}

/// A box in CSS pixels of the page's viewport, rounded.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Middle,
    Right,
}

/// The person's input for a page they took over. `x` and `y` are CSS
/// pixels of the viewport; `modifiers` is a bit set: Alt 1, Ctrl 2,
/// Meta 4, Shift 8 (as CDP has it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InputEvent {
    MouseMove {
        x: i32,
        y: i32,
        #[serde(default)]
        modifiers: u8,
    },
    MouseDown {
        x: i32,
        y: i32,
        button: MouseButton,
        /// 1 for a click, 2 for the second of a double click.
        clicks: u8,
        #[serde(default)]
        modifiers: u8,
    },
    MouseUp {
        x: i32,
        y: i32,
        button: MouseButton,
        clicks: u8,
        #[serde(default)]
        modifiers: u8,
    },
    Wheel {
        x: i32,
        y: i32,
        delta_x: i32,
        delta_y: i32,
        #[serde(default)]
        modifiers: u8,
    },
    /// `key` and `code` as in `KeyboardEvent`; `text` what the key types.
    KeyDown {
        key: String,
        code: String,
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        modifiers: u8,
    },
    KeyUp {
        key: String,
        code: String,
        #[serde(default)]
        modifiers: u8,
    },
}

/// Where an element's code may come from, read from what the page's build
/// exposes (React dev builds, `data-source` attributes). Always a guess.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceGuess {
    pub component: Option<String>,
    pub file: Option<String>,
    pub line: Option<u32>,
}

/// An element the person picked, as the agent gets it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pick {
    pub pick_id: String,
    pub url: String,
    /// A CSS selector that finds it.
    pub selector: String,
    /// A role-and-name locator, e.g. `button "Save"`.
    pub locator: String,
    pub tag: String,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub classes: Vec<String>,
    /// Its other attributes.
    #[serde(default)]
    pub attributes: BTreeMap<String, String>,
    /// The first 200 characters of its text.
    pub text: String,
    /// `outerHTML`, cut to 2 KiB.
    pub html: String,
    pub rect: Rect,
    /// `color`, `background-color`, `font-size`, `font-family`,
    /// `font-weight`, `display`, `position`, `margin`, `padding`, `border`.
    #[serde(default)]
    pub styles: BTreeMap<String, String>,
    #[serde(default)]
    pub source: Option<SourceGuess>,
    /// The person's note for it.
    #[serde(default)]
    pub note: String,
}

/// What a screencast frame shows, to map the canvas onto the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameMetadata {
    /// The viewport in CSS pixels.
    pub width: u32,
    pub height: u32,
    pub scroll_x: i32,
    pub scroll_y: i32,
}

/// Why a session's agent browser cannot run, for the pane to say what helps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserRefusal {
    /// Neither Chromium nor Google Chrome was found when Ovra started.
    NoChromium,
    /// The sandbox it runs in is unavailable on this computer.
    NoSandbox,
    /// Not on this system yet (Linux only for now).
    NotSupported,
    /// The session has no netproxy of its own for the browser to go out
    /// through.
    NotSandboxed,
    SessionEnded,
}

/// Whether a session's browser can run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum BrowserAvailability {
    Available,
    /// `reason` is the core's words, with the detail the code lacks.
    Refused {
        code: BrowserRefusal,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum BrowserRequest {
    /// Whether the session's browser can run, without starting it.
    /// Answers `browser.status`.
    #[serde(rename = "browser.status")]
    Status { session: SessionId },
    /// Opens a page in the session's browser, starting it if needed.
    /// Answers `browser.page`.
    #[serde(rename = "browser.open")]
    Open {
        session: SessionId,
        url: String,
        #[serde(default)]
        width: Option<u32>,
        #[serde(default)]
        height: Option<u32>,
    },
    /// Answers `ok`.
    #[serde(rename = "browser.close")]
    Close { page: PageId },
    /// Frames flow only while a panel shows the page. Answers `ok`.
    #[serde(rename = "browser.screencast")]
    Screencast { page: PageId, on: bool },
    /// The person's input for the page. Answers `ok`.
    #[serde(rename = "browser.input")]
    Input { page: PageId, event: InputEvent },
    /// The element at a point, or its ancestor `up` levels above, for the
    /// pick overlay. Answers `browser.picked`.
    #[serde(rename = "browser.pick")]
    Pick {
        page: PageId,
        x: i32,
        y: i32,
        #[serde(default)]
        up: u32,
    },
    /// The picks of a message the person sends, with their notes; the
    /// session's next message carries them. Answers `ok`.
    #[serde(rename = "browser.attach")]
    Attach { page: PageId, picks: Vec<Pick> },
    /// The person's answer to `browser.navigation_asked`, kept for the
    /// origin and session. Answers `ok`.
    #[serde(rename = "browser.answer_navigation")]
    AnswerNavigation {
        page: PageId,
        origin: String,
        allow: bool,
        /// A script the agent wants to run on a page the person typed into
        /// (`browser_eval`), not a navigation.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        script: bool,
    },
    /// The person allows `site` for the session's agent browser alone, from
    /// an agent's settings request: its origins load without asking, and
    /// the browser's door of the netproxy reaches that host and port (both
    /// 443 and 80 without one). The agent's commands never do. Answers `ok`.
    #[serde(rename = "browser.allow_site")]
    AllowSite {
        session: SessionId,
        site: crate::protocol::netproxy::AllowedHost,
    },
    /// The screenshots the session's agent took with `browser_screenshot`
    /// and `browser_sizes`,
    /// the last few, oldest first, without their images: what the person
    /// looks at in Reviews. They outlive the session's browser. Answers
    /// `browser.shots`.
    #[serde(rename = "browser.shots")]
    Shots { session: SessionId },
    /// One of them, as a PNG. Answers `browser.shot`.
    #[serde(rename = "browser.shot")]
    Shot { session: SessionId, id: u64 },
    /// The recordings the session's agent made of its pages with
    /// `browser_record`, the last few, oldest first, without their frames.
    /// Answers `browser.recordings`.
    #[serde(rename = "browser.recordings")]
    Recordings { session: SessionId },
    /// One of them, frame by frame. Answers `browser.recording`.
    #[serde(rename = "browser.recording")]
    Recording { session: SessionId, id: u64 },
    /// The errors and warnings a page logged after line `since`, the
    /// latest 50, for the strip under Preview. Answers `browser.console`.
    #[serde(rename = "browser.console")]
    Console {
        page: PageId,
        #[serde(default)]
        since: u64,
    },
}

/// A line a page logged; `text` comes from the page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsoleLine {
    /// Numbered from 1 per page.
    pub n: u64,
    /// `error` or `warning`.
    pub level: String,
    pub text: String,
    /// Where it was logged or thrown, innermost first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stack: Vec<StackFrame>,
}

/// One call of a stack a page logged, as the browser ran it. Lines and
/// columns count from 1. All of it comes from the page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackFrame {
    #[serde(default)]
    pub function: String,
    pub url: String,
    pub line: u32,
    pub column: u32,
    /// The original file, by the script's source map, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SourcePlace>,
}

/// A place in a script's original source: `path` is as the source map
/// names it, made relative (`src/cart.ts`) where it looks like a file of
/// the project served as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourcePlace {
    pub path: String,
    pub line: u32,
    pub column: u32,
}

/// A recording an agent made of a page of its browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordingInfo {
    pub id: u64,
    /// The page when the recording started; both come from the page.
    pub url: String,
    pub title: String,
    pub frames: u32,
    /// How long it ran, in milliseconds.
    pub ms: u64,
}

/// One frame of a recording: `ms` from its start, `jpeg` base64.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedFrame {
    pub ms: u64,
    pub jpeg: String,
}

/// A screenshot an agent took of a page of its browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShotInfo {
    pub id: u64,
    /// The page when the agent took it; both come from the page.
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum BrowserResponse {
    #[serde(rename = "browser.page")]
    Page(PageInfo),
    #[serde(rename = "browser.picked")]
    Picked(Box<Pick>),
    #[serde(rename = "browser.status")]
    Status(BrowserAvailability),
    #[serde(rename = "browser.shots")]
    Shots(Vec<ShotInfo>),
    /// `png` is base64.
    #[serde(rename = "browser.shot")]
    Shot { png: String },
    #[serde(rename = "browser.recordings")]
    Recordings(Vec<RecordingInfo>),
    #[serde(rename = "browser.recording")]
    Recording { frames: Vec<RecordedFrame> },
    #[serde(rename = "browser.console")]
    Console { lines: Vec<ConsoleLine> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum BrowserEvent {
    /// A screencast frame: `jpeg` is base64.
    #[serde(rename = "browser.frame")]
    Frame {
        page: PageId,
        jpeg: String,
        metadata: FrameMetadata,
    },
    /// A session's pages, after any opened, closed or navigated.
    #[serde(rename = "browser.pages")]
    Pages {
        session: SessionId,
        pages: Vec<PageInfo>,
    },
    /// The page wants an origin that is not a granted server; the person
    /// answers with `browser.answer_navigation`.
    #[serde(rename = "browser.navigation_asked")]
    NavigationAsked {
        page: PageId,
        session: SessionId,
        origin: String,
        /// A script the agent wants to run on a page the person typed into
        /// (`browser_eval`), not a navigation.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        script: bool,
    },
    /// An agent is about to act on a page, for the person watching it:
    /// `caption` says what in a few words ("Clicks Sign in", the name from
    /// the page), `at` where, in CSS pixels of the viewport, when known.
    #[serde(rename = "browser.acting")]
    Acting {
        page: PageId,
        session: SessionId,
        caption: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<Spot>,
    },
}

/// A point in CSS pixels of the page's viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spot {
    pub x: i32,
    pub y: i32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::audit::{AuditEvent, NavigationBy};
    use crate::protocol::{Event, Request, Response};

    fn page() -> PageId {
        PageId("pg1".into())
    }

    #[test]
    fn wire_format_is_stable() {
        let pick = Pick {
            pick_id: "pk1".into(),
            url: "http://localhost:5173/".into(),
            selector: "main > button.save".into(),
            locator: "button \"Save\"".into(),
            tag: "button".into(),
            id: None,
            classes: vec!["save".into()],
            attributes: BTreeMap::from([("type".into(), "submit".into())]),
            text: "Save".into(),
            html: "<button class=\"save\" type=\"submit\">Save</button>".into(),
            rect: Rect {
                x: 10,
                y: 20,
                width: 80,
                height: 24,
            },
            styles: BTreeMap::from([("color".into(), "rgb(0, 0, 0)".into())]),
            source: Some(SourceGuess {
                component: Some("SaveButton".into()),
                file: Some("src/Save.tsx".into()),
                line: Some(12),
            }),
            note: "make it blue".into(),
        };
        let info = PageInfo {
            id: page(),
            session: SessionId("s1".into()),
            url: "http://localhost:5173/".into(),
            title: "Demo".into(),
            conditions: Vec::new(),
        };
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::Browser(BrowserRequest::Input { page: page(), event: InputEvent::MouseDown {
                    x: 15, y: 25, button: MouseButton::Left, clicks: 1, modifiers: 8,
                }}),
                Request::Browser(BrowserRequest::Input { page: page(), event: InputEvent::KeyDown {
                    key: "a".into(), code: "KeyA".into(), text: Some("a".into()), modifiers: 0,
                }}),
                Request::Browser(BrowserRequest::Attach { page: page(), picks: vec![pick.clone()] }),
            ],
            "responses": [
                Response::Browser(BrowserResponse::Page(info.clone())),
                Response::Browser(BrowserResponse::Picked(Box::new(pick))),
                Response::Browser(BrowserResponse::Status(BrowserAvailability::Available)),
                Response::Browser(BrowserResponse::Status(BrowserAvailability::Refused {
                    code: BrowserRefusal::NoChromium,
                    reason: "install Chromium or Google Chrome".into(),
                })),
                Response::Browser(BrowserResponse::Shots(vec![ShotInfo {
                    id: 1,
                    url: "http://localhost:5173/".into(),
                    title: "Demo".into(),
                }])),
                Response::Browser(BrowserResponse::Shot { png: "iVBORw==".into() }),
                Response::Browser(BrowserResponse::Recordings(vec![RecordingInfo {
                    id: 1,
                    url: "http://localhost:5173/".into(),
                    title: "Demo".into(),
                    frames: 12,
                    ms: 2400,
                }])),
                Response::Browser(BrowserResponse::Recording {
                    frames: vec![RecordedFrame { ms: 0, jpeg: "/9j/4A==".into() }],
                }),
                Response::Browser(BrowserResponse::Console {
                    lines: vec![ConsoleLine { n: 3, level: "error".into(), text: "x is not defined".into(), stack: Vec::new() }],
                }),
            ],
            "events": [
                Event::from(BrowserEvent::Frame {
                    page: page(),
                    jpeg: "/9j/4A==".into(),
                    metadata: FrameMetadata { width: 1280, height: 800, scroll_x: 0, scroll_y: 120 },
                }),
                Event::from(BrowserEvent::Pages { session: SessionId("s1".into()), pages: vec![info] }),
                Event::from(BrowserEvent::NavigationAsked {
                    page: page(),
                    session: SessionId("s1".into()),
                    origin: "https://example.com".into(),
                    script: false,
                }),
                Event::from(BrowserEvent::Acting {
                    page: page(),
                    session: SessionId("s1".into()),
                    caption: "Clicks Sign in".into(),
                    at: Some(Spot { x: 640, y: 212 }),
                }),
            ],
            "audit": [
                AuditEvent::BrowserNavigation {
                    origin: "https://example.com".into(),
                    allowed: false,
                    by: NavigationBy::NoAnswer,
                    script: false,
                },
            ],
        }));
    }

    #[test]
    fn every_request_round_trips() {
        let requests = [
            serde_json::json!({"method": "browser.status", "params": {"session": "s1"}}),
            serde_json::json!({"method": "browser.open", "params": {"session": "s1", "url": "http://localhost:5173/", "width": null, "height": 800}}),
            serde_json::json!({"method": "browser.close", "params": {"page": "pg1"}}),
            serde_json::json!({"method": "browser.screencast", "params": {"page": "pg1", "on": true}}),
            serde_json::json!({"method": "browser.input", "params": {"page": "pg1", "event": {"kind": "wheel", "x": 1, "y": 2, "delta_x": 0, "delta_y": -120, "modifiers": 0}}}),
            serde_json::json!({"method": "browser.input", "params": {"page": "pg1", "event": {"kind": "key_up", "key": "Enter", "code": "Enter", "modifiers": 0}}}),
            serde_json::json!({"method": "browser.pick", "params": {"page": "pg1", "x": 3, "y": 4, "up": 1}}),
            serde_json::json!({"method": "browser.answer_navigation", "params": {"page": "pg1", "origin": "https://example.com", "allow": false}}),
            serde_json::json!({"method": "browser.allow_site", "params": {"session": "s1", "site": {"host": "example.com", "port": 443}}}),
            serde_json::json!({"method": "browser.shots", "params": {"session": "s1"}}),
            serde_json::json!({"method": "browser.shot", "params": {"session": "s1", "id": 2}}),
        ];
        for json in requests {
            let parsed: Request = serde_json::from_value(json.clone()).expect("request");
            assert!(matches!(parsed, Request::Browser(_)), "{json}");
            assert_eq!(serde_json::to_value(&parsed).ok(), Some(json));
        }
    }
}
