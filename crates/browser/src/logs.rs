//! A page's console messages and requests, kept in rings and numbered
//! from 1, from the CDP events of the `Runtime`, `Log` and `Network`
//! domains.

use std::collections::{HashMap, VecDeque};

use ovra_core::services::{Body, ConsoleEntry, NetworkEntry, RequestDetail};
use serde_json::Value;

/// Entries kept of each kind; older ones drop out.
const RING: usize = 1000;

/// A console message is cut to this many characters.
const TEXT_LIMIT: usize = 4096;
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
        self.console_n += 1;
        let entry = ConsoleEntry {
            n: self.console_n,
            level: level.to_owned(),
            text: text.chars().take(TEXT_LIMIT).collect(),
        };
        push(&mut self.console, entry);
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

    /// Takes in one event; any other event is ignored.
    pub(crate) fn event(&mut self, method: &str, params: &Value) {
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
                self.log(level, text.join(" "));
            }
            "Runtime.exceptionThrown" => {
                let details = &params["exceptionDetails"];
                let text = details["exception"]["description"]
                    .as_str()
                    .or(details["text"].as_str())
                    .unwrap_or("an exception");
                self.log("error", text.to_owned());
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
