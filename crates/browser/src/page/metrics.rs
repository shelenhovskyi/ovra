//! How fast a page loaded and how heavy it is, read from the browser's
//! performance timeline in Ovra's isolated world: the page's own scripts
//! cannot change the functions it calls, it reads only entry types the
//! browser alone makes (a page's own marks share the timeline), and only
//! numbers come back.

use ovra_core::protocol::ErrorCode;
use ovra_core::services::{PageMetrics, Result};
use serde_json::json;

use super::{Page, error};

/// Reads the timeline; buffered entries come back from `takeRecords`
/// at once, so nothing waits.
const METRICS: &str = r#"(() => {
  const seen = (type) => {
    try {
      const o = new PerformanceObserver(() => {});
      o.observe({ type, buffered: true });
      const found = o.takeRecords();
      o.disconnect();
      return found;
    } catch {
      return [];
    }
  };
  const whole = (n) => (typeof n === "number" && Number.isSafeInteger(Math.round(n)) ? Math.round(n) : null);
  const ms = (n) => (whole(n) > 0 ? whole(n) : null);
  const nav = performance.getEntriesByType("navigation")[0];
  const fcp = performance.getEntriesByType("paint").find((e) => e.name === "first-contentful-paint");
  const lcp = seen("largest-contentful-paint").at(-1);
  const shifts = seen("layout-shift").filter((s) => !s.hadRecentInput);
  const frames = seen("long-animation-frame");
  const resources = performance.getEntriesByType("resource");
  const bytes = (e) => (typeof e?.transferSize === "number" ? e.transferSize : 0);
  return {
    ttfb_ms: ms(nav?.responseStart),
    fcp_ms: ms(fcp?.startTime),
    lcp_ms: ms(lcp?.startTime),
    dom_content_loaded_ms: ms(nav?.domContentLoadedEventEnd),
    load_ms: ms(nav?.loadEventEnd),
    cls: shifts.length ? Math.round(shifts.reduce((a, s) => a + s.value, 0) * 1000) / 1000 : null,
    long_frames: frames.length,
    blocking_ms: whole(frames.reduce((a, f) => a + (f.blockingDuration || 0), 0)) ?? 0,
    requests: resources.length,
    transfer_bytes: whole(resources.reduce((a, r) => a + bytes(r), bytes(nav))) ?? 0,
    dom_nodes: document.getElementsByTagName("*").length,
    js_heap_bytes: performance.memory ? whole(performance.memory.usedJSHeapSize) : null,
  };
})()"#;

impl Page {
    pub(crate) async fn metrics(&self) -> Result<PageMetrics> {
        let world = self.world().await?;
        let read = json!({"expression": METRICS, "contextId": world, "returnByValue": true});
        let answer = self.call("Runtime.evaluate", read).await?;
        if answer.get("exceptionDetails").is_some() {
            return Err(error(ErrorCode::Internal, "the page could not be measured"));
        }
        measured(answer["result"]["value"].clone())
    }
}

fn measured(value: serde_json::Value) -> Result<PageMetrics> {
    serde_json::from_value(value)
        .map_err(|e| error(ErrorCode::Internal, format!("page metrics: {e}")))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::measured;

    #[test]
    fn the_browsers_answer_reads_with_nulls_and_refuses_a_fraction() {
        let read = measured(
            json!({"ttfb_ms": null, "lcp_ms": 900, "cls": 0.12, "long_frames": 2,
            "blocking_ms": 70, "requests": 3, "transfer_bytes": 2048, "dom_nodes": 40, "js_heap_bytes": null}),
        );
        let read = read.expect("reads");
        assert_eq!(
            (read.lcp_ms, read.ttfb_ms, read.cls),
            (Some(900), None, Some(0.12))
        );
        assert!(measured(json!({"fcp_ms": 1e300})).is_err());
    }
}
