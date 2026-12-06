//! A page's console messages and requests, kept in rings and numbered
//! from 1, from the CDP events of the `Runtime`, `Log` and `Network`
//! domains.

use std::collections::{HashMap, VecDeque};

use ovra_core::protocol::browser::{SourcePlace, StackFrame};
use ovra_core::services::{Body, ConsoleEntry, NetworkEntry, RequestDetail};
use serde_json::Value;

/// Entries kept of each kind; older ones drop out.
const RING: usize = 1000;

/// A console message is cut to this many characters.
const TEXT_LIMIT: usize = 4096;
/// The innermost calls of a stack kept, and the longest URL or function
/// name kept of one.
const FRAMES_KEPT: usize = 10;
const FRAME_TEXT: usize = 500;

/// An error's or warning's calls still to be looked up in source maps:
/// its number, and each call's script id, line and column from 0.
#[derive(Debug)]
pub(crate) struct Unmapped {
    pub(crate) n: u64,
    pub(crate) calls: Vec<(String, u32, u32)>,
}

/// The calls of CDP's `stackTrace`, innermost first, and the same as
/// [`Unmapped`] calls.
fn stack(trace: &Value) -> (Vec<StackFrame>, Vec<(String, u32, u32)>) {
    let calls = trace["callFrames"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let number = |v: &Value| {
        v.as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or_default()
    };
    let cut = |v: &Value| {
        v.as_str()
            .unwrap_or_default()
            .chars()
            .take(FRAME_TEXT)
            .collect::<String>()
    };
    calls
        .iter()
        .take(FRAMES_KEPT)
        .map(|c| {
            let (line, column) = (number(&c["lineNumber"]), number(&c["columnNumber"]));
            let frame = StackFrame {
                function: cut(&c["functionName"]),
                url: cut(&c["url"]),
                line: line.saturating_add(1),
                column: column.saturating_add(1),
                source: None,
            };
            (frame, (cut(&c["scriptId"]), line, column))
        })
        .unzip()
}
/// A header value is kept to this many characters, a name to this many,
/// and a request's first this many headers.
const HEADER_LIMIT: usize = 8192;
const NAME_LIMIT: usize = 256;
const HEADERS_KEPT: usize = 100;
/// A post body the event carried is kept to this many bytes, so a page's
/// ring stays small; a longer one is asked for again when it is read.
const POST_KEPT: usize = 16 * 1024;
/// A body is kept and answered to this many bytes of text.
const BODY_LIMIT: usize = 64 * 1024;

/// What a request's entry does not say, kept beside it for
/// `browser_request` while the entry is in the ring.
#[derive(Debug, Clone, Default)]
pub(crate) struct Detail {
    /// CDP's request id: the response body is asked for by it.
    pub(crate) id: String,
    resource: String,
    sender: String,
    request_headers: Vec<(String, String)>,
    response_headers: Vec<(String, String)>,
    mime_type: String,
    started_ms: Option<u64>,
    /// CDP's monotonic seconds at the start and at the end.
    began: Option<f64>,
    ended: Option<f64>,
    /// The body Chromium sent with the event, else whether it has one to
    /// ask for.
    pub(crate) post: Option<Body>,
    pub(crate) has_post: bool,
    /// Whether its answer finished loading: only then its body can be read.
    pub(crate) finished: bool,
}

impl Detail {
    pub(crate) fn answer(&self, entry: NetworkEntry) -> RequestDetail {
        let took_ms = match (self.began, self.ended) {
            (Some(a), Some(b)) if b >= a => Some(((b - a) * 1000.0).round() as u64),
            _ => None,
        };
        RequestDetail {
            entry,
            resource: self.resource.clone(),
            sender: self.sender.clone(),
            request_headers: self.request_headers.clone(),
            response_headers: self.response_headers.clone(),
            mime_type: self.mime_type.clone(),
            started_ms: self.started_ms,
            took_ms,
            request_body: None,
            response_body: None,
        }
    }
}

/// A body's text as kept: cut at [`BODY_LIMIT`] bytes on a character
/// boundary.
pub(crate) fn text_body(text: &str) -> Body {
    let mut end = text.len().min(BODY_LIMIT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    Body {
        text: text[..end].to_owned(),
        bytes: text.len() as u64,
        binary: false,
        cut: end < text.len(),
    }
}

/// CDP's headers object as pairs: the first [`HEADERS_KEPT`], each name
/// cut at [`NAME_LIMIT`] and each value at [`HEADER_LIMIT`] characters.
fn headers(value: &Value) -> Vec<(String, String)> {
    let Some(map) = value.as_object() else {
        return Vec::new();
    };
    map.iter()
        .take(HEADERS_KEPT)
        .map(|(name, value)| {
            let value = value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned);
            (
                name.chars().take(NAME_LIMIT).collect(),
                value.chars().take(HEADER_LIMIT).collect(),
            )
        })
        .collect()
}

#[derive(Debug, Default)]
pub(crate) struct Logs {
    console: VecDeque<ConsoleEntry>,
    console_n: u64,
    network: VecDeque<NetworkEntry>,
    network_n: u64,
    /// CDP's request id to the number of its latest entry.
    requests: HashMap<String, u64>,
    /// Each entry's detail, by its number.
    details: HashMap<u64, Detail>,
}

fn push<T>(ring: &mut VecDeque<T>, entry: T) {
    if ring.len() == RING {
        ring.pop_front();
    }
    ring.push_back(entry);
}

/// What `console.log` and friends print for one argument.
fn shown(arg: &Value) -> String {
    match arg.get("value") {
        Some(Value::String(s)) => s.clone(),
        Some(value) if !value.is_null() => value.to_string(),
        _ => arg["description"]
            .as_str()
            .or(arg["type"].as_str())
            .unwrap_or_default()
            .to_owned(),
    }
}

fn after<T: Clone>(ring: &VecDeque<T>, n: impl Fn(&T) -> u64, since: u64, limit: usize) -> Vec<T> {
    ring.iter()
        .filter(|e| n(e) > since)
        .take(limit)
        .cloned()
        .collect()
}

impl Logs {
    fn log(&mut self, level: &str, text: String) {
        self.logged(level, text, Vec::new());
    }

    fn logged(&mut self, level: &str, text: String, stack: Vec<StackFrame>) {
        self.console_n += 1;
        let entry = ConsoleEntry {
            n: self.console_n,
            level: level.to_owned(),
            text: text.chars().take(TEXT_LIMIT).collect(),
            stack,
        };
        push(&mut self.console, entry);
    }

    /// An error or warning with its stack: kept, and its calls handed
    /// back to be looked up in source maps.
    fn thrown(&mut self, level: &str, text: String, trace: &Value) -> Option<Unmapped> {
        let (frames, calls) = stack(trace);
        self.logged(level, text, frames);
        (!calls.is_empty()).then_some(Unmapped {
            n: self.console_n,
            calls,
        })
    }

    /// Sets where the calls of message `n` are in the original sources;
    /// nothing if it dropped out meanwhile.
    pub(crate) fn mapped(&mut self, n: u64, places: Vec<Option<SourcePlace>>) {
        if let Some(entry) = self.console.iter_mut().rev().find(|e| e.n == n) {
            for (frame, place) in entry.stack.iter_mut().zip(places) {
                frame.source = place;
            }
        }
    }

    fn entry(&mut self, id: &str) -> Option<&mut NetworkEntry> {
        let n = *self.requests.get(id)?;
        self.network.iter_mut().rev().find(|e| e.n == n)
    }

    fn detail(&mut self, id: &str) -> Option<&mut Detail> {
        let n = *self.requests.get(id)?;
        self.details.get_mut(&n)
    }

    /// Entry `n` and its detail, while it is kept; whether it is the
    /// latest entry of its request (a redirect's earlier hops have no body
    /// to read).
    pub(crate) fn request(&self, n: u64) -> Option<(NetworkEntry, Detail, bool)> {
        let entry = self.network.iter().rev().find(|e| e.n == n)?.clone();
        let detail = self.details.get(&n)?.clone();
        let latest = self.requests.get(&detail.id) == Some(&n);
        Some((entry, detail, latest))
    }

    /// Takes in one event; any other event is ignored. An error or
    /// warning with a stack hands back its calls to map.
    pub(crate) fn event(&mut self, method: &str, params: &Value) -> Option<Unmapped> {
        match method {
            "Runtime.consoleAPICalled" => {
                let level = match params["type"].as_str().unwrap_or_default() {
                    "info" => "info",
                    "warning" => "warning",
                    "error" | "assert" => "error",
                    "debug" => "debug",
                    _ => "log",
                };
                let args = params["args"].as_array().into_iter().flatten();
                let text: Vec<String> = args.map(shown).collect();
                if matches!(level, "error" | "warning") {
                    return self.thrown(level, text.join(" "), &params["stackTrace"]);
                }
                self.log(level, text.join(" "));
            }
            "Runtime.exceptionThrown" => {
                let details = &params["exceptionDetails"];
                let text = details["exception"]["description"]
                    .as_str()
                    .or(details["text"].as_str())
                    .unwrap_or("an exception");
                return self.thrown("error", text.to_owned(), &details["stackTrace"]);
            }
            "Log.entryAdded" => {
                let entry = &params["entry"];
                let level = match entry["level"].as_str().unwrap_or_default() {
                    "verbose" => "debug",
                    "warning" => "warning",
                    "error" => "error",
                    _ => "info",
                };
                self.log(level, entry["text"].as_str().unwrap_or_default().to_owned());
            }
            "Network.requestWillBeSent" => {
                let id = params["requestId"].as_str().unwrap_or_default().to_owned();
                // A redirect: the same request id, after the answer that
                // redirected it.
                if let Some(status) = params["redirectResponse"]["status"].as_u64()
                    && let Some(entry) = self.entry(&id)
                {
                    entry.status = u16::try_from(status).ok();
                }
                self.network_n += 1;
                let request = &params["request"];
                let entry = NetworkEntry {
                    n: self.network_n,
                    method: request["method"].as_str().unwrap_or("GET").to_owned(),
                    url: request["url"].as_str().unwrap_or_default().to_owned(),
                    status: None,
                    error: None,
                };
                let post = request["postData"]
                    .as_str()
                    .filter(|p| p.len() <= POST_KEPT)
                    .map(text_body);
                let detail = Detail {
                    id: id.clone(),
                    resource: params["type"].as_str().unwrap_or_default().to_owned(),
                    sender: params["documentURL"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                    request_headers: headers(&request["headers"]),
                    started_ms: params["wallTime"]
                        .as_f64()
                        .map(|s| (s * 1000.0).round() as u64),
                    began: params["timestamp"].as_f64(),
                    has_post: post.is_some()
                        || request["postData"].is_string()
                        || request["hasPostData"] == true,
                    post,
                    ..Detail::default()
                };
                if self.network.len() == RING
                    && let Some(oldest) = self.network.front()
                {
                    self.details.remove(&oldest.n);
                }
                push(&mut self.network, entry);
                self.details.insert(self.network_n, detail);
                self.requests.insert(id, self.network_n);
                if self.requests.len() > RING * 2 {
                    let oldest = self.network.front().map_or(0, |e| e.n);
                    self.requests.retain(|_, n| *n >= oldest);
                }
            }
            "Network.responseReceived" => {
                let id = params["requestId"].as_str().unwrap_or_default();
                let response = &params["response"];
                let status = response["status"].as_u64();
                if let Some(entry) = self.entry(id) {
                    entry.status = status.and_then(|s| u16::try_from(s).ok());
                }
                if let Some(detail) = self.detail(id) {
                    detail.response_headers = headers(&response["headers"]);
                    response["mimeType"]
                        .as_str()
                        .unwrap_or_default()
                        .clone_into(&mut detail.mime_type);
                    // What was sent, when the browser says it in full.
                    let sent = headers(&response["requestHeaders"]);
                    if !sent.is_empty() {
                        detail.request_headers = sent;
                    }
                }
            }
            "Network.loadingFinished" => {
                let id = params["requestId"].as_str().unwrap_or_default();
                let at = params["timestamp"].as_f64();
                if let Some(detail) = self.detail(id) {
                    detail.finished = true;
                    detail.ended = at;
                }
            }
            "Network.loadingFailed" => {
                let id = params["requestId"].as_str().unwrap_or_default();
                // `inspector`: Ovra held it, its origin was not allowed.
                let error = match params["blockedReason"].as_str() {
                    Some("inspector") => "not allowed".to_owned(),
                    Some(reason) => format!("blocked: {reason}"),
                    None => params["errorText"].as_str().unwrap_or("failed").to_owned(),
                };
                if let Some(entry) = self.entry(id) {
                    entry.status = None;
                    entry.error = Some(error);
                }
                let at = params["timestamp"].as_f64();
                if let Some(detail) = self.detail(id) {
                    detail.ended = at;
                }
            }
            _ => {}
        }
        None
    }

    pub(crate) fn console(&self, since: u64, limit: usize) -> Vec<ConsoleEntry> {
        after(&self.console, |e| e.n, since, limit)
    }

    pub(crate) fn network(&self, since: u64, limit: usize) -> Vec<NetworkEntry> {
        after(&self.network, |e| e.n, since, limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn console_and_network_events_become_numbered_entries() {
        let mut logs = Logs::default();
        let events = [
            (
                "Runtime.consoleAPICalled",
                json!({"type": "log", "args": [
                    {"type": "string", "value": "count"}, {"type": "number", "value": 3},
                    {"type": "object", "description": "Object"}, {"type": "undefined"},
                ]}),
            ),
            (
                "Runtime.consoleAPICalled",
                json!({"type": "warning", "args": [{"type": "string", "value": "w"}]}),
            ),
            (
                "Log.entryAdded",
                json!({"entry": {"level": "error", "text": "Failed to load resource"}}),
            ),
            (
                "Runtime.exceptionThrown",
                json!({"exceptionDetails": {"text": "Uncaught", "exception": {"description": "TypeError: x is null"}}}),
            ),
            (
                "Network.requestWillBeSent",
                json!({"requestId": "1", "request": {"method": "GET", "url": "http://a/"}}),
            ),
            (
                "Network.requestWillBeSent",
                json!({"requestId": "1", "request": {"method": "GET", "url": "http://a/home"}, "redirectResponse": {"status": 302}}),
            ),
            (
                "Network.responseReceived",
                json!({"requestId": "1", "response": {"status": 200}}),
            ),
            (
                "Network.requestWillBeSent",
                json!({"requestId": "2", "request": {"method": "POST", "url": "https://x.example/api"}}),
            ),
            (
                "Network.loadingFailed",
                json!({"requestId": "2", "errorText": "net::ERR_TUNNEL_CONNECTION_FAILED"}),
            ),
            ("Page.loadEventFired", json!({})),
        ];
        for (method, params) in &events {
            logs.event(method, params);
        }
        let console: Vec<String> = logs
            .console(1, 10)
            .iter()
            .map(|e| format!("{} {} {}", e.n, e.level, e.text))
            .collect();
        assert_eq!(
            console,
            [
                "2 warning w",
                "3 error Failed to load resource",
                "4 error TypeError: x is null"
            ]
        );
        assert_eq!(logs.console(0, 1)[0].text, "count 3 Object undefined");
        let network: Vec<String> = logs
            .network(0, 10)
            .iter()
            .map(|e| {
                format!(
                    "{} {} {} {:?} {:?}",
                    e.n, e.method, e.url, e.status, e.error
                )
            })
            .collect();
        insta::assert_debug_snapshot!(network);
    }

    #[test]
    fn an_errors_stack_is_kept_and_mapped_later() {
        let mut logs = Logs::default();
        let trace = json!({"callFrames": [
            {"functionName": "add", "scriptId": "7", "url": "http://a/app.js", "lineNumber": 1, "columnNumber": 2},
            {"functionName": "", "scriptId": "7", "url": "http://a/app.js", "lineNumber": 3, "columnNumber": 0},
        ]});
        let thrown = json!({"exceptionDetails": {"text": "Uncaught", "stackTrace": trace}});
        let unmapped = logs.event("Runtime.exceptionThrown", &thrown);
        let unmapped = unmapped.expect("calls to map");
        assert_eq!(
            unmapped.calls,
            [("7".to_owned(), 1, 2), ("7".to_owned(), 3, 0)]
        );
        // A plain log keeps no stack.
        let log = json!({"type": "log", "args": [], "stackTrace": trace});
        assert!(logs.event("Runtime.consoleAPICalled", &log).is_none());
        let place = SourcePlace {
            path: "src/cart.ts".into(),
            line: 41,
            column: 5,
        };
        logs.mapped(unmapped.n, vec![Some(place.clone()), None]);
        let stack = &logs.console(0, 1)[0].stack;
        assert_eq!((stack[0].line, stack[0].column), (2, 3));
        assert_eq!(
            (stack[0].source.as_ref(), stack[1].source.as_ref()),
            (Some(&place), None)
        );
    }

    #[test]
    fn rings_keep_the_newest_entries() {
        let mut logs = Logs::default();
        for i in 0..RING + 5 {
            let args = json!({"type": "log", "args": [{"type": "number", "value": i}]});
            logs.event("Runtime.consoleAPICalled", &args);
        }
        let kept = logs.console(0, usize::MAX);
        assert_eq!((kept.len(), kept[0].n), (RING, 6));
    }
}
