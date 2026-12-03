//! The page's accessibility problems (`browser_audit`), checked in Ovra's
//! isolated world: the page's scripts cannot change the functions it
//! calls. Where and what each element says come from the page.

use ovra_core::protocol::ErrorCode;
use ovra_core::services::{AuditFinding, Result};
use serde_json::json;

use super::{Page, error};

/// At most this many problems, the first found.
const MAX_FINDINGS: usize = 50;

const AUDIT: &str = r##"(() => {
  const found = [];
  const cut = (s, n) => (s.length > n ? s.slice(0, n - 1) + "…" : s);
  const path = (el) => {
    const parts = [];
    for (let e = el; e && e.nodeType === 1 && parts.length < 4; e = e.parentElement) {
      let part = e.localName;
      if (e.id) { parts.unshift(part + "#" + e.id); break; }
      const cls = [...e.classList].slice(0, 2).join(".");
      if (cls) part += "." + cls;
      parts.unshift(part);
    }
    return cut(parts.join(" > "), 120);
  };
  const add = (rule, el, text) => {
    if (found.length < 50) found.push({ rule, element: el ? path(el) : "", text: cut((text || "").trim().replace(/\s+/g, " "), 80) });
  };
  const shown = (el) => {
    const r = el.getBoundingClientRect();
    const s = getComputedStyle(el);
    return r.width > 0 && r.height > 0 && s.visibility !== "hidden" && s.display !== "none" && el.closest("[aria-hidden=true]") === null;
  };
  const named = (el) => {
    const by = (el.getAttribute("aria-labelledby") || "").split(/\s+/).filter(Boolean)
      .map((id) => document.getElementById(id)?.textContent || "").join(" ");
    const alt = [...el.querySelectorAll("img[alt]")].map((i) => i.alt).join(" ");
    return [el.getAttribute("aria-label"), by, el.textContent, el.getAttribute("title"), alt].some((t) => t && t.trim());
  };
  if (!document.documentElement.lang) add("html-lang", document.documentElement, "");
  if (!document.title.trim()) add("document-title", null, "");
  const all = [...document.body?.querySelectorAll("*") ?? []].slice(0, 5000);
  for (const el of all) {
    const tag = el.localName;
    const role = el.getAttribute("role");
    if (tag === "img" && !el.hasAttribute("alt") && role !== "presentation" && role !== "none" && shown(el)) add("image-alt", el, el.getAttribute("src") || "");
    if ((tag === "button" || (tag === "a" && el.hasAttribute("href")) || role === "button" || role === "link") && shown(el) && !named(el)) add("control-name", el, el.outerHTML);
    if ((tag === "select" || tag === "textarea" || (tag === "input" && !["hidden", "button", "submit", "reset", "image"].includes(el.type))) && shown(el)) {
      const labelled = (el.labels && el.labels.length > 0) || el.getAttribute("aria-label")?.trim() || el.getAttribute("aria-labelledby") || el.getAttribute("title")?.trim();
      if (!labelled) add("form-label", el, el.getAttribute("placeholder") || el.getAttribute("name") || "");
    }
  }
  let level = 0;
  for (const h of document.querySelectorAll("h1, h2, h3, h4, h5, h6")) {
    if (!shown(h)) continue;
    const n = Number(h.localName[1]);
    if (level && n > level + 1) add("heading-order", h, h.textContent);
    level = n;
  }
  const rgba = (c) => {
    const m = c.match(/rgba?\(([^)]+)\)/);
    if (!m) return null;
    const [r, g, b, a = 1] = m[1].split(/[\s,\/]+/).filter(Boolean).map(Number);
    return [r, g, b, a];
  };
  const over = (top, under) => top.slice(0, 3).map((v, i) => v * top[3] + under[i] * (1 - top[3]));
  const lum = (c) => {
    const [r, g, b] = c.map((v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; });
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const background = (el) => {
    const layers = [];
    for (let e = el; e; e = e.parentElement) {
      const s = getComputedStyle(e);
      if (s.backgroundImage !== "none") return null;
      const c = rgba(s.backgroundColor);
      if (c && c[3] > 0) { layers.push(c); if (c[3] >= 1) break; }
    }
    return layers.reduceRight((under, top) => over(top, under), [255, 255, 255]);
  };
  for (const el of all) {
    if (found.length >= 50) break;
    const text = [...el.childNodes].filter((n) => n.nodeType === 3).map((n) => n.textContent).join("").trim();
    if (!text || !shown(el)) continue;
    const s = getComputedStyle(el);
    const fg = rgba(s.color);
    const bg = background(el);
    if (!fg || !bg) continue;
    const [a, b] = [lum(over(fg, bg)), lum(bg)];
    const ratio = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
    const size = parseFloat(s.fontSize);
    const large = size >= 24 || (size >= 18.66 && Number(s.fontWeight) >= 700);
    const need = large ? 3 : 4.5;
    if (ratio < need) add("color-contrast", el, ratio.toFixed(2) + " (needs " + need + "): " + text);
  }
  return found;
})()"##;

impl Page {
    pub(crate) async fn audit(&self) -> Result<Vec<AuditFinding>> {
        let world = self.world().await?;
        let read = json!({"expression": AUDIT, "contextId": world, "returnByValue": true});
        let answer = self.call("Runtime.evaluate", read).await?;
        if answer.get("exceptionDetails").is_some() {
            return Err(error(ErrorCode::Internal, "the page could not be audited"));
        }
        let mut found: Vec<AuditFinding> =
            serde_json::from_value(answer["result"]["value"].clone())
                .map_err(|e| error(ErrorCode::Internal, format!("page audit: {e}")))?;
        found.truncate(MAX_FINDINGS);
        Ok(found)
    }
}
