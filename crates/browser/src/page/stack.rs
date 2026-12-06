//! Stacks of a page's errors mapped to the original sources: the
//! scripts' source maps are read through the browser itself (so through
//! the session's network rules), once per map, and kept for the page.

use std::sync::Arc;

use base64::Engine as _;
use serde_json::{Value, json};

use super::{Page, lock};
use crate::logs::Unmapped;
use crate::sourcemap::{MAP_LIMIT, SourceMap, data_url, resolve};

/// Scripts with source maps a page remembers, and maps it keeps.
const SCRIPTS_KEPT: usize = 5000;
const MAPS_KEPT: usize = 32;
/// Bytes asked for at once while reading a map.
const CHUNK: usize = 1024 * 1024;

impl Page {
    /// A script the page parsed: remembered if it names a source map.
    pub(super) fn script(&self, params: &Value) {
        let map = params["sourceMapURL"].as_str().unwrap_or_default();
        let (Some(id), false) = (params["scriptId"].as_str(), map.is_empty()) else {
            return;
        };
        let url = params["url"].as_str().unwrap_or_default();
        let mut state = lock(&self.state);
        if state.scripts.len() >= SCRIPTS_KEPT {
            state.scripts.clear();
        }
        let map = resolve(url, map);
        state.scripts.insert(id.to_owned(), (url.to_owned(), map));
    }

    /// Looks the calls of a logged message up in their scripts' source
    /// maps and sets what it found.
    pub(super) async fn map_stack(&self, unmapped: Unmapped) {
        let mut places = Vec::with_capacity(unmapped.calls.len());
        for (script, line, column) in &unmapped.calls {
            let map = self.source_map(script).await;
            places.push(map.and_then(|m| m.find(*line, *column)));
        }
        if places.iter().any(Option::is_some) {
            lock(&self.state).logs.mapped(unmapped.n, places);
        }
    }

    /// The source map of `script`, read once.
    async fn source_map(&self, script: &str) -> Option<Arc<SourceMap>> {
        let url = lock(&self.state).scripts.get(script)?.1.clone();
        if let Some(known) = lock(&self.state).maps.get(&url) {
            return known.clone();
        }
        let read = match data_url(&url) {
            Some(bytes) => Some(bytes),
            None => self.load(&url).await,
        };
        let map = read
            .filter(|b| b.len() <= MAP_LIMIT)
            .and_then(|b| SourceMap::parse(&b, &url))
            .map(Arc::new);
        let mut state = lock(&self.state);
        if state.maps.len() >= MAPS_KEPT {
            state.maps.clear();
        }
        state.maps.insert(url, map.clone());
        map
    }

    /// `url` loaded by the browser for the page's frame, as the page
    /// itself could; `None` if it fails or is too big.
    async fn load(&self, url: &str) -> Option<Vec<u8>> {
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return None;
        }
        let ask = json!({"frameId": self.target, "url": url,
            "options": {"disableCache": false, "includeCredentials": false}});
        let loaded = self.call("Network.loadNetworkResource", ask).await.ok()?;
        let resource = &loaded["resource"];
        let stream = resource["stream"].as_str()?.to_owned();
        let mut bytes = Vec::new();
        let mut ok = resource["success"] == true;
        while ok {
            let chunk = self
                .call("IO.read", json!({"handle": stream, "size": CHUNK}))
                .await
                .ok()?;
            let data = chunk["data"].as_str().unwrap_or_default();
            if chunk["base64Encoded"] == true {
                bytes.extend(
                    base64::engine::general_purpose::STANDARD
                        .decode(data)
                        .ok()?,
                );
            } else {
                bytes.extend_from_slice(data.as_bytes());
            }
            if bytes.len() > MAP_LIMIT {
                ok = false;
            } else if chunk["eof"] == true {
                break;
            }
        }
        self.send("IO.close", json!({ "handle": stream }));
        ok.then_some(bytes)
    }
}
