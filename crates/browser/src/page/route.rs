//! Made-up answers for a page's `fetch` and XHR requests (`browser_route`):
//! the page sees an empty list or a server error without the request
//! leaving the browser. Documents stay held for the sink as before.

use base64::Engine as _;
use ovra_core::services::{Result, Route};
use serde_json::{Value, json};

use super::{Page, hold_documents, lock};
use crate::origin::origin;

impl Page {
    /// Answers matching requests from `routes` from now on; with none,
    /// fetch and XHR go on unpaused again.
    pub(crate) async fn route(&self, routes: Vec<Route>) -> Result<()> {
        let mut patterns = hold_documents(self.proxy_token.as_deref());
        if !routes.is_empty()
            && let Some(list) = patterns["patterns"].as_array_mut()
        {
            for kind in ["XHR", "Fetch"] {
                list.push(
                    json!({"urlPattern": "*", "resourceType": kind, "requestStage": "Request"}),
                );
            }
        }
        {
            let mut state = lock(&self.state);
            state.routes_origin = if routes.is_empty() {
                None
            } else {
                origin(&state.url)
            };
            state.routes = routes;
        }
        self.call("Fetch.enable", patterns).await?;
        Ok(())
    }

    /// The main frame loads `url`: routes set on another origin end, so
    /// they never answer a site they were not checked against.
    pub(super) fn leaving(&self, url: &str) {
        let mut state = lock(&self.state);
        if state.routes.is_empty() || state.routes_origin == origin(url) {
            return;
        }
        state.routes.clear();
        state.routes_origin = None;
        drop(state);
        self.cdp.send(
            Some(&self.cdp_session),
            "Fetch.enable",
            hold_documents(self.proxy_token.as_deref()),
        );
    }

    /// The CDP command for a paused fetch or XHR request: the first
    /// route's answer that matches its URL, or on to the network.
    /// Only the main frame's requests, while it is on the routes' origin.
    pub(super) fn answer(&self, request: &str, url: &str, main: bool) -> (&'static str, Value) {
        let state = lock(&self.state);
        let here =
            main && state.routes_origin.is_some() && state.routes_origin == origin(&state.url);
        let found = here
            .then(|| state.routes.iter().find(|r| matches(&r.url, url)))
            .flatten();
        let Some(route) = found else {
            return ("Fetch.continueRequest", json!({ "requestId": request }));
        };
        let body = base64::engine::general_purpose::STANDARD.encode(&route.body);
        let headers = json!([
            {"name": "Content-Type", "value": route.content_type},
            {"name": "Access-Control-Allow-Origin", "value": "*"},
        ]);
        let answer = json!({"requestId": request, "responseCode": route.status,
            "responseHeaders": headers, "body": body});
        ("Fetch.fulfillRequest", answer)
    }
}

/// Whether `url` matches `pattern`, where `*` matches any run of characters.
fn matches(pattern: &str, url: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = url.strip_prefix(first) else {
        return false;
    };
    let mut parts: Vec<&str> = parts.collect();
    let Some(last) = parts.pop() else {
        return rest.is_empty();
    };
    for part in parts {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn stars_match_any_run_of_characters() {
        assert!(matches(
            "http://localhost:5173/api/items",
            "http://localhost:5173/api/items"
        ));
        assert!(!matches(
            "http://localhost:5173/api/items",
            "http://localhost:5173/api/items?x"
        ));
        assert!(matches("*/api/*", "http://localhost:5173/api/items?page=2"));
        assert!(matches("*", "http://a/"));
        assert!(!matches("*/api/*", "http://localhost:5173/apis"));
        assert!(matches("*/a*b", "http://x/a-b"));
        assert!(!matches("*/a*b*c", "http://x/acb"));
    }
}
