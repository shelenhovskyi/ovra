//! Stacks of a page's errors mapped to the original sources: the
//! scripts' source maps are read through the browser itself (so through
//! the session's network rules), once per map, and kept for the page.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use base64::Engine as _;
use ovra_services::protocol::browser::SourcePlace;
use serde_json::{Value, json};

use super::{Page, lock};
use crate::logs::Unmapped;
use crate::sourcemap::{MAP_LIMIT, SourceMap, data_url, resolve};

/// Scripts with source maps a page remembers, and the bytes of their
/// map URLs (an inline `data:` map is all in its URL).
const SCRIPTS_KEPT: usize = 5000;
const SCRIPT_BYTES: usize = 64 * 1024 * 1024;
/// The longest map URL kept, other than a `data:` one.
const URL_LIMIT: usize = 2048;
/// About how many bytes of read maps a page keeps.
const MAPS_COST: usize = 128 * 1024 * 1024;
/// Stacks waiting to be mapped; more are left as they are.
const WAITING_KEPT: usize = 16;
/// Bytes asked for at once while reading a map.
const CHUNK: usize = 1024 * 1024;

/// What a page knows of its scripts' source maps.
#[derive(Debug, Default)]
pub(super) struct Maps {
    /// Scripts that name a source map: id to the map's URL.
    scripts: HashMap<String, String>,
    script_bytes: usize,
    /// Maps read, by URL; `None` where one could not be read.
    read: HashMap<String, Option<Arc<SourceMap>>>,
    cost: usize,
    /// Stacks waiting, and whether a task maps them now.
    waiting: VecDeque<Unmapped>,
    busy: bool,
    /// Counts documents: a map read for an older one is not kept.
    document: u64,
}

impl Maps {
    /// The page went to another document: its scripts are gone.
    pub(super) fn clear(&mut self) {
        *self = Self {
            busy: self.busy,
            document: self.document + 1,
            ..Self::default()
        };
    }
}

impl Page {
    /// A script the page parsed: remembered if it names a source map.
    pub(super) fn script(&self, params: &Value) {
        let Some(id) = params["scriptId"].as_str() else {
            return;
        };
        let url = params["url"].as_str().unwrap_or_default();
        let map = params["sourceMapURL"].as_str().unwrap_or_default();
        let map = if map.is_empty() {
            None
        } else {
            Some(resolve(url, map)).filter(|map| {
                let limit = if map.starts_with("data:") {
                    MAP_LIMIT / 3 * 4 + 1024
                } else {
                    URL_LIMIT
                };
                map.len() <= limit
            })
        };
        let mut state = lock(&self.state);
        let maps = &mut state.maps;
        if let Some(old) = maps.scripts.remove(id) {
            maps.script_bytes -= old.len();
        }
        let Some(map) = map else { return };
        if maps.scripts.len() >= SCRIPTS_KEPT || maps.script_bytes + map.len() > SCRIPT_BYTES {
            maps.scripts.clear();
            maps.script_bytes = 0;
        }
        maps.script_bytes += map.len();
        maps.scripts.insert(id.to_owned(), map);
    }

    /// A logged message's stack to map: one task per page maps them in
    /// turn, so a page that throws in a loop costs one map read at a time.
    pub(super) fn map_later(self: &Arc<Self>, unmapped: Unmapped) {
        let mut state = lock(&self.state);
        let maps = &mut state.maps;
        if maps.waiting.len() >= WAITING_KEPT {
            return;
        }
        maps.waiting.push_back(unmapped);
        if maps.busy {
            return;
        }
        maps.busy = true;
        let page = self.clone();
        tokio::spawn(async move {
            loop {
                let next = {
                    let mut state = lock(&page.state);
                    let next = state.maps.waiting.pop_front();
                    state.maps.busy = next.is_some();
                    next
                };
                let Some(unmapped) = next else { return };
                page.map_stack(unmapped).await;
            }
        });
    }

    /// Whether stacks wait or are being mapped.
    #[cfg(test)]
    pub(crate) fn mapping(&self) -> bool {
        let state = lock(&self.state);
        state.maps.busy || !state.maps.waiting.is_empty()
    }

    /// Looks the calls of a logged message up in their scripts' source
    /// maps and sets what it found.
    async fn map_stack(&self, unmapped: Unmapped) {
        // Script ids belong to the document the stack was logged in.
        let document = lock(&self.state).maps.document;
        let mut places = Vec::with_capacity(unmapped.calls.len());
        for (script, line, column) in &unmapped.calls {
            let map = self.source_map(script, document).await;
            places.push(map.and_then(|m| m.find(*line, *column)));
        }
        if places.iter().any(Option::is_some) {
            lock(&self.state).logs.mapped(unmapped.n, places);
        }
    }

    /// Where line and column (from 0) of `script` are in the original
    /// source, if the page has a map for it.
    pub(super) async fn original(
        &self,
        script: &str,
        line: u32,
        column: u32,
    ) -> Option<SourcePlace> {
        let document = lock(&self.state).maps.document;
        self.source_map(script, document).await?.find(line, column)
    }

    /// The source map of `script`, read once.
    async fn source_map(&self, script: &str, document: u64) -> Option<Arc<SourceMap>> {
        let url = {
            let state = lock(&self.state);
            if state.maps.document != document {
                return None;
            }
            let url = state.maps.scripts.get(script)?;
            if let Some(known) = state.maps.read.get(url) {
                return known.clone();
            }
            url.clone()
        };
        let read = match data_url(&url) {
            Some(bytes) => Some(bytes),
            None => self.load(&url).await,
        };
        let map = match read.filter(|b| b.len() <= MAP_LIMIT) {
            Some(bytes) => {
                let at = url.clone();
                tokio::task::spawn_blocking(move || SourceMap::parse(&bytes, &at))
                    .await
                    .ok()
                    .flatten()
                    .map(Arc::new)
            }
            None => None,
        };
        let cost = map.as_ref().map_or(0, |m| m.cost()) + url.len();
        let mut state = lock(&self.state);
        let maps = &mut state.maps;
        if maps.document != document {
            return map;
        }
        if maps.cost + cost > MAPS_COST {
            maps.read.clear();
            maps.cost = 0;
        }
        maps.cost += cost;
        maps.read.insert(url, map.clone());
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
        // A stream Chromium opens after this call timed out stays open
        // until the page closes: at most one per map URL per document.
        let loaded = self.call("Network.loadNetworkResource", ask).await.ok()?;
        let resource = &loaded["resource"];
        let stream = resource["stream"].as_str()?.to_owned();
        let bytes = if resource["success"] == true {
            self.read_stream(&stream).await
        } else {
            None
        };
        self.send("IO.close", json!({ "handle": stream }));
        bytes
    }

    /// All of a stream, if it ends within `MAP_LIMIT` bytes.
    async fn read_stream(&self, stream: &str) -> Option<Vec<u8>> {
        let mut bytes = Vec::new();
        loop {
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
                return None;
            }
            if chunk["eof"] == true {
                return Some(bytes);
            }
        }
    }
}
