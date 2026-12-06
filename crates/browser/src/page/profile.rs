//! `browser_profile`: a CPU or heap sampling profile of the page, summed
//! per function, the largest own share first, in the original sources.

use std::collections::HashMap;
use std::time::Duration;

use ovra_core::services::{Profile, ProfileLine, Profiling, Result};
use serde_json::{Value, json};
use tokio::time::Instant;

use ovra_core::protocol::{ErrorCode, ProtocolError};

use super::{Page, lock};

/// Functions a profile lists.
const TOP: usize = 15;
/// Microseconds between CPU samples, and bytes between heap samples.
const CPU_INTERVAL_US: u64 = 1000;
const HEAP_INTERVAL: u64 = 32 * 1024;

/// One function as V8 names it: name, script, URL, line and column from 0.
type Key = (String, String, String, u32, u32);

fn key(frame: &Value) -> Key {
    let number = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    (
        text(&frame["functionName"]),
        text(&frame["scriptId"]),
        text(&frame["url"]),
        number(&frame["lineNumber"]),
        number(&frame["columnNumber"]),
    )
}

/// What a profile is not about: the root and the time the page idled.
fn skipped(key: &Key) -> bool {
    matches!(key.0.as_str(), "(root)" | "(idle)") && key.2.is_empty()
}

/// Own and total shares per function, summed.
#[derive(Default)]
struct Sums {
    keys: Vec<Key>,
    index: HashMap<Key, usize>,
    own: Vec<u64>,
    total: Vec<u64>,
}

impl Sums {
    fn at(&mut self, key: Key) -> usize {
        if let Some(&i) = self.index.get(&key) {
            return i;
        }
        self.keys.push(key.clone());
        self.own.push(0);
        self.total.push(0);
        self.index.insert(key, self.keys.len() - 1);
        self.keys.len() - 1
    }

    /// `value` for the innermost of `path` and, once each, for every
    /// function on it: recursion counts once.
    fn add(&mut self, path: &[usize], value: u64) {
        let Some(&own) = path.last() else { return };
        self.own[own] += value;
        let mut seen: Vec<usize> = Vec::with_capacity(path.len());
        for &i in path {
            if !seen.contains(&i) {
                seen.push(i);
                self.total[i] += value;
            }
        }
    }

    /// The largest own shares first, without skipped frames.
    fn top(self) -> Vec<(Key, u64, u64)> {
        let mut all: Vec<(Key, u64, u64)> = self
            .keys
            .into_iter()
            .zip(self.own)
            .zip(self.total)
            .map(|((k, own), total)| (k, own, total))
            .filter(|(k, own, _)| *own > 0 && !skipped(k))
            .collect();
        all.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)));
        all.truncate(TOP);
        all
    }
}

/// A CPU profile's samples, as milliseconds per function.
fn cpu_sums(profile: &Value) -> Vec<(Key, u64, u64)> {
    let nodes = profile["nodes"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut sums = Sums::default();
    let mut of: HashMap<u64, (usize, Option<u64>)> = HashMap::new();
    let mut parents: HashMap<u64, u64> = HashMap::new();
    for node in nodes {
        let id = node["id"].as_u64().unwrap_or_default();
        for child in node["children"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            if let Some(child) = child.as_u64() {
                parents.insert(child, id);
            }
        }
        of.insert(id, (sums.at(key(&node["callFrame"])), None));
    }
    let samples = profile["samples"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let span = profile["endTime"]
        .as_u64()
        .unwrap_or_default()
        .saturating_sub(profile["startTime"].as_u64().unwrap_or_default());
    let each = span
        .checked_div(samples.len() as u64)
        .unwrap_or(CPU_INTERVAL_US);
    let mut paths: HashMap<u64, Vec<usize>> = HashMap::new();
    for sample in samples {
        let Some(leaf) = sample.as_u64() else {
            continue;
        };
        let path = paths.entry(leaf).or_insert_with(|| {
            let mut path = Vec::new();
            let mut at = Some(leaf);
            // A cycle in a broken profile ends at the node count.
            while let (Some(id), true) = (at, path.len() <= of.len()) {
                if let Some((i, _)) = of.get(&id) {
                    path.push(*i);
                }
                at = parents.get(&id).copied();
            }
            path.reverse();
            path
        });
        let path = path.clone();
        sums.add(&path, each);
    }
    sums.top()
        .into_iter()
        .map(|(k, own, total)| (k, own / 1000, total / 1000))
        .collect()
}

/// A heap sampling profile's live bytes per function.
fn heap_sums(head: &Value) -> Vec<(Key, u64, u64)> {
    let mut sums = Sums::default();
    let mut path: Vec<usize> = Vec::new();
    let mut stack = vec![(head, 0usize)];
    while let Some((node, depth)) = stack.pop() {
        path.truncate(depth);
        path.push(sums.at(key(&node["callFrame"])));
        sums.add(&path, node["selfSize"].as_u64().unwrap_or_default());
        for child in node["children"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            stack.push((child, depth + 1));
        }
    }
    sums.top()
}

/// Turns a profiler off however its profile ends: done, failed or dropped
/// with the agent's call.
struct Running<'a> {
    page: &'a Page,
    off: &'static str,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.page.send(self.off, json!({}));
        lock(&self.page.state).profiling = false;
    }
}

impl Page {
    /// Profiles the page for `seconds`.
    pub(crate) async fn profile(&self, kind: Profiling, seconds: u32) -> Result<Profile> {
        {
            let mut state = lock(&self.state);
            if state.profiling {
                return Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    "a profile of this page is running already",
                ));
            }
            state.profiling = true;
        }
        let off = match kind {
            Profiling::Cpu => "Profiler.disable",
            Profiling::Heap => "HeapProfiler.disable",
        };
        let running = Running { page: self, off };
        let started = Instant::now();
        let wait = Duration::from_secs(u64::from(seconds));
        let (sums, heap) = match kind {
            Profiling::Cpu => {
                let ran = async {
                    self.call("Profiler.enable", json!({})).await?;
                    self.call(
                        "Profiler.setSamplingInterval",
                        json!({"interval": CPU_INTERVAL_US}),
                    )
                    .await?;
                    self.call("Profiler.start", json!({})).await?;
                    tokio::time::sleep(wait).await;
                    self.call("Profiler.stop", json!({})).await
                }
                .await;
                (cpu_sums(&ran?["profile"]), None)
            }
            Profiling::Heap => {
                let ran = async {
                    self.call("HeapProfiler.enable", json!({})).await?;
                    let interval = json!({"samplingInterval": HEAP_INTERVAL});
                    self.call("HeapProfiler.startSampling", interval).await?;
                    tokio::time::sleep(wait).await;
                    // What is garbage now would not be alive.
                    self.call("HeapProfiler.collectGarbage", json!({})).await?;
                    let profile = self.call("HeapProfiler.stopSampling", json!({})).await?;
                    let usage = self.call("Runtime.getHeapUsage", json!({})).await?;
                    Ok::<_, ProtocolError>((profile, usage))
                }
                .await;
                let (profile, usage) = ran?;
                let bytes = |v: &Value| v.as_f64().unwrap_or_default() as u64;
                let heap = (bytes(&usage["usedSize"]), bytes(&usage["totalSize"]));
                (heap_sums(&profile["profile"]["head"]), Some(heap))
            }
        };
        drop(running);
        let mut top = Vec::with_capacity(sums.len());
        for ((function, script, url, line, column), own, total) in sums {
            let source = self.original(&script, line, column).await;
            top.push(ProfileLine {
                function,
                url,
                line: line.saturating_add(1),
                column: column.saturating_add(1),
                source,
                own,
                total,
            });
        }
        let took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        Ok(Profile {
            kind,
            took_ms,
            heap,
            top,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(name: &str) -> Value {
        json!({"functionName": name, "scriptId": "1", "url": "http://a/app.js", "lineNumber": 0, "columnNumber": 0})
    }

    #[test]
    fn cpu_time_counts_each_function_once_per_sample() {
        // root > add > add (recursion) ; root > (idle)
        let profile = json!({
            "nodes": [
                {"id": 1, "callFrame": {"functionName": "(root)", "scriptId": "0", "url": ""}, "children": [2, 4]},
                {"id": 2, "callFrame": frame("add"), "children": [3]},
                {"id": 3, "callFrame": frame("add"), "children": [5]},
                {"id": 4, "callFrame": {"functionName": "(idle)", "scriptId": "0", "url": ""}},
                {"id": 5, "callFrame": frame("sum")},
            ],
            "samples": [3, 3, 5, 4],
            "startTime": 0, "endTime": 8000,
        });
        let sums: Vec<_> = cpu_sums(&profile)
            .into_iter()
            .map(|(k, own, total)| (k.0, own, total))
            .collect();
        assert_eq!(sums, [("add".into(), 4, 6), ("sum".into(), 2, 2)]);
    }

    #[test]
    fn a_cycle_in_a_broken_profile_ends() {
        let profile = json!({
            "nodes": [
                {"id": 1, "callFrame": frame("a"), "children": [2]},
                {"id": 2, "callFrame": frame("b"), "children": [1]},
            ],
            "samples": [2], "startTime": 0, "endTime": 1000,
        });
        let names: Vec<_> = cpu_sums(&profile).into_iter().map(|(k, ..)| k.0).collect();
        assert_eq!(names, ["b"]);
    }

    #[test]
    fn live_bytes_sum_down_the_tree() {
        let head = json!({"callFrame": {"functionName": "(root)", "url": ""}, "selfSize": 0, "children": [
            {"callFrame": frame("load"), "selfSize": 100, "children": [
                {"callFrame": frame("parse"), "selfSize": 900, "children": []},
            ]},
        ]});
        let sums: Vec<_> = heap_sums(&head)
            .into_iter()
            .map(|(k, own, total)| (k.0, own, total))
            .collect();
        assert_eq!(
            sums,
            [("parse".into(), 900, 900), ("load".into(), 100, 1000)]
        );
    }
}
