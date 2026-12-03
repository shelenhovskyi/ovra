//! How fast a page loaded and how heavy it is, read from the browser's
//! performance timeline in Ovra's isolated world: the page's own scripts
//! cannot change the functions it calls, and only numbers come back.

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
  const ms = (n) => (typeof n === "number" && n > 0 ? Math.round(n) : null);
  const nav = performance.getEntriesByType("navigation")[0];
  const fcp = performance.getEntriesByName("first-contentful-paint")[0];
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
    blocking_ms: Math.round(frames.reduce((a, f) => a + (f.blockingDuration || 0), 0)),
    requests: resources.length,
    transfer_bytes: resources.reduce((a, r) => a + bytes(r), bytes(nav)),
    dom_nodes: document.getElementsByTagName("*").length,
    js_heap_bytes: performance.memory ? performance.memory.usedJSHeapSize : null,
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
        serde_json::from_value(answer["result"]["value"].clone())
            .map_err(|e| error(ErrorCode::Internal, format!("page metrics: {e}")))
    }
}
