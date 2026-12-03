//! The agent's other ways to act on a page: hover, tap, scroll, drag,
//! choose options, point something out to the person, size the viewport
//! as a device.

use ovra_core::protocol::ErrorCode;
use ovra_core::protocol::browser::{InputEvent, MouseButton};
use ovra_core::services::{Result, Viewport};
use serde_json::{Value, json};

use super::element::stale;
use super::{Page, error};

/// Steps of a drag between its two ends: enough for a page that follows
/// the pointer to see it move.
const DRAG_STEPS: i32 = 8;

/// Sets the options of a `<select>` (`this`) whose value or text is one
/// of `values`, as a person choosing them would: then `input` and `change`.
const SELECT: &str = r"function (values) {
  if (this.tagName !== 'SELECT') return 'the element is not a <select>';
  let found = 0;
  for (const o of this.options) {
    const on = values.includes(o.value) || values.includes(o.label.trim());
    if (on && (this.multiple || found === 0)) { o.selected = true; found++; }
    else if (this.multiple) o.selected = false;
  }
  if (!found) return 'no option has the value or text ' + JSON.stringify(values);
  this.dispatchEvent(new Event('input', { bubbles: true }));
  this.dispatchEvent(new Event('change', { bubbles: true }));
  return '';
}";

/// Outlines `this` in violet with `note` beside it, over the page and out
/// of its reach (a closed shadow root), until the page is pressed or a key
/// is pressed, or the next point. Kept in Ovra's isolated world.
const POINT: &str = r"function (note) {
  const w = globalThis;
  if (w.__ovraPoint) w.__ovraPoint();
  const host = document.createElement('div');
  host.style.cssText = 'all:initial;position:fixed;inset:0;pointer-events:none;z-index:2147483647';
  const root = host.attachShadow({ mode: 'closed' });
  const box = document.createElement('div');
  box.style.cssText = 'position:fixed;box-sizing:border-box;border:2px solid #8b5cf6;border-radius:4px;box-shadow:0 0 0 4px rgba(139,92,246,.25)';
  const label = document.createElement('div');
  label.textContent = note;
  label.style.cssText = 'position:fixed;max-width:280px;padding:4px 8px;border-radius:6px;background:#7c3aed;color:#fff;font:13px/1.35 system-ui,sans-serif;white-space:pre-wrap';
  root.append(box);
  if (note) root.append(label);
  document.documentElement.append(host);
  const el = this;
  const place = () => {
    const r = el.getBoundingClientRect();
    box.style.left = r.left - 3 + 'px';
    box.style.top = r.top - 3 + 'px';
    box.style.width = r.width + 6 + 'px';
    box.style.height = r.height + 6 + 'px';
    if (!note) return;
    const below = r.bottom + 8 + label.offsetHeight < innerHeight;
    label.style.left = Math.max(4, Math.min(r.left, innerWidth - label.offsetWidth - 4)) + 'px';
    label.style.top = (below ? r.bottom + 8 : Math.max(4, r.top - label.offsetHeight - 8)) + 'px';
  };
  const end = () => {
    host.remove();
    removeEventListener('scroll', place, true);
    removeEventListener('resize', place);
    removeEventListener('pointerdown', end, true);
    removeEventListener('keydown', end, true);
    w.__ovraPoint = null;
  };
  place();
  addEventListener('scroll', place, true);
  addEventListener('resize', place);
  addEventListener('pointerdown', end, true);
  addEventListener('keydown', end, true);
  w.__ovraPoint = end;
}";

/// Takes the point away, in Ovra's isolated world.
const UNPOINT: &str = "globalThis.__ovraPoint && globalThis.__ovraPoint()";

impl Page {
    pub(super) async fn hover(&self, target: &str) -> Result<()> {
        let (x, y) = self.center(self.node(target)?).await?;
        self.input(&[InputEvent::MouseMove { x, y, modifiers: 0 }])
            .await
    }

    pub(super) async fn tap(&self, target: &str) -> Result<()> {
        let (x, y) = self.center(self.node(target)?).await?;
        let at = json!([{ "x": x, "y": y }]);
        self.call(
            "Input.dispatchTouchEvent",
            json!({"type": "touchStart", "touchPoints": at}),
        )
        .await?;
        self.call(
            "Input.dispatchTouchEvent",
            json!({"type": "touchEnd", "touchPoints": []}),
        )
        .await?;
        Ok(())
    }

    pub(super) async fn scroll(&self, target: Option<&str>, dx: i32, dy: i32) -> Result<()> {
        let (x, y) = match target {
            Some(target) => self.center(self.node(target)?).await?,
            None => {
                let metrics = self.call("Page.getLayoutMetrics", json!({})).await?;
                let view = &metrics["cssLayoutViewport"];
                let half = |key: &str| (view[key].as_f64().unwrap_or_default() / 2.0) as i32;
                (half("clientWidth"), half("clientHeight"))
            }
        };
        let wheel = InputEvent::Wheel {
            x,
            y,
            delta_x: dx,
            delta_y: dy,
            modifiers: 0,
        };
        self.input(&[wheel]).await
    }

    pub(super) async fn drag(&self, from: &str, to: &str) -> Result<()> {
        let (from, to) = (self.node(from)?, self.node(to)?);
        let (tx, ty) = self.center(to).await?;
        let (fx, fy) = self.center(from).await?;
        let mut events = vec![
            InputEvent::MouseMove {
                x: fx,
                y: fy,
                modifiers: 0,
            },
            InputEvent::MouseDown {
                x: fx,
                y: fy,
                button: MouseButton::Left,
                clicks: 1,
                modifiers: 0,
            },
        ];
        events.extend((1..=DRAG_STEPS).map(|i| InputEvent::MouseMove {
            x: fx + (tx - fx) * i / DRAG_STEPS,
            y: fy + (ty - fy) * i / DRAG_STEPS,
            modifiers: 0,
        }));
        events.push(InputEvent::MouseUp {
            x: tx,
            y: ty,
            button: MouseButton::Left,
            clicks: 1,
            modifiers: 0,
        });
        self.input(&events).await
    }

    /// The element of `target` as an object of Ovra's isolated world.
    async fn object(&self, target: &str) -> Result<Value> {
        let backend = self.node(target)?;
        let world = self.world().await?;
        let resolved = self
            .call(
                "DOM.resolveNode",
                json!({"backendNodeId": backend, "executionContextId": world}),
            )
            .await
            .map_err(stale)?;
        Ok(resolved["object"]["objectId"].clone())
    }

    pub(super) async fn select(&self, target: &str, values: Vec<String>) -> Result<()> {
        let object = self.object(target).await?;
        let answer = self
            .on(&object, SELECT, json!([{ "value": values }]), true)
            .await?;
        match answer["value"].as_str() {
            Some("") => Ok(()),
            Some(why) => Err(error(ErrorCode::BadRequest, why)),
            None => Err(error(ErrorCode::Internal, "choosing the option failed")),
        }
    }

    pub(super) async fn point(&self, target: Option<&str>, note: String) -> Result<()> {
        let Some(target) = target else {
            let world = self.world().await?;
            let read = json!({"expression": UNPOINT, "contextId": world});
            self.call("Runtime.evaluate", read).await?;
            return Ok(());
        };
        let backend = self.node(target)?;
        self.call(
            "DOM.scrollIntoViewIfNeeded",
            json!({ "backendNodeId": backend }),
        )
        .await
        .map_err(stale)?;
        let object = self.object(target).await?;
        self.on(&object, POINT, json!([{ "value": note }]), true)
            .await?;
        Ok(())
    }

    pub(super) async fn emulate(&self, viewport: Viewport) -> Result<()> {
        let metrics = json!({
            "width": viewport.width,
            "height": viewport.height,
            "deviceScaleFactor": viewport.scale,
            "mobile": viewport.mobile,
        });
        self.call("Emulation.setDeviceMetricsOverride", metrics)
            .await?;
        let touch = json!({"enabled": viewport.mobile, "maxTouchPoints": if viewport.mobile { 5 } else { 1 }});
        self.call("Emulation.setTouchEmulationEnabled", touch)
            .await?;
        Ok(())
    }
}
