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
  // MAX_FINDINGS in Rust.
  const MAX = 50;
  const found = [];
  const one = (s) => String(s).replace(/\s+/g, " ").trim();
  // Cut by code points and never leave half a surrogate pair: CDP would
  // send it as JSON no parser takes.
  const cut = (s, n) => {
    const a = [...s];
    return (a.length > n ? a.slice(0, n - 1).join("") + "…" : s).toWellFormed();
  };
  const path = (el) => {
    const parts = [];
    for (let e = el; e && e.nodeType === 1 && parts.length < 4; e = e.parentElement) {
      let part = e.localName;
      if (e.id) { parts.unshift(part + "#" + e.id); break; }
      const cls = [...e.classList].slice(0, 2).join(".");
      if (cls) part += "." + cls;
      parts.unshift(part);
    }
    return cut(one(parts.join(" > ")), 120);
  };
  const add = (rule, el, text) => {
    if (found.length < MAX) found.push({ rule, element: el ? path(el) : "", text: cut(one((text || "").slice(0, 400)), 80) });
  };
  const shown = (el) => {
    const r = el.getBoundingClientRect();
    const s = getComputedStyle(el);
    return r.width > 0 && r.height > 0 && s.visibility !== "hidden" && s.display !== "none" && el.closest("[aria-hidden=true]") === null;
  };
  const text = (t) => Boolean(t && t.trim());
  const named = (el) => {
    const by = (el.getAttribute("aria-labelledby") || "").split(/\s+/).filter(Boolean)
      .map((id) => document.getElementById(id)?.textContent || "").join(" ");
    const alt = [...el.querySelectorAll("img[alt]")].map((i) => i.alt).join(" ");
    // Submit and reset inputs have a name of their own without a value.
    const value = el.localName === "input" ? (el.type === "button" ? el.value : el.value || el.type) : "";
    const child = el.querySelector('[aria-label]:not([aria-label=""]), [aria-labelledby]');
    return child !== null || [el.getAttribute("aria-label"), by, el.textContent, el.getAttribute("title"), alt, value].some(text);
  };
  if (!document.documentElement.lang) add("html-lang", document.documentElement, "");
  if (!text(document.title)) add("document-title", null, "");
  const nodes = document.body ? document.body.getElementsByTagName("*") : [];
  const all = [];
  for (let i = 0; i < nodes.length && i < 5000; i++) all.push(nodes[i]);
  const control = (el) => {
    const tag = el.localName;
    const role = el.getAttribute("role");
    return tag === "button" || (tag === "a" && el.hasAttribute("href")) || role === "button" || role === "link"
      || (tag === "input" && ["button", "submit", "reset"].includes(el.type));
  };
  for (const el of all) {
    if (found.length >= MAX) break;
    const tag = el.localName;
    const role = el.getAttribute("role");
    if (tag === "img" && !el.hasAttribute("alt") && role !== "presentation" && role !== "none"
      && !["aria-label", "aria-labelledby", "title"].some((a) => text(el.getAttribute(a))) && shown(el)) {
      add("image-alt", el, el.getAttribute("src") || "");
    }
    if (control(el) && shown(el) && !named(el)) add("control-name", el, el.outerHTML.slice(0, 400));
    if ((tag === "select" || tag === "textarea" || (tag === "input" && !["hidden", "button", "submit", "reset", "image"].includes(el.type))) && shown(el)) {
      const labelled = (el.labels && el.labels.length > 0) || text(el.getAttribute("aria-label")) || el.getAttribute("aria-labelledby") || text(el.getAttribute("title"));
      if (!labelled) add("form-label", el, el.getAttribute("placeholder") || el.getAttribute("name") || "");
    }
  }
  let level = 0;
  for (const h of all) {
    if (!/^h[1-6]$/.test(h.localName) || !shown(h)) continue;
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
  const painted = (s) => s.backgroundImage !== "none" || (rgba(s.backgroundColor)?.[3] ?? 0) > 0;
  // What is drawn behind the text at its centre, as the browser stacks it;
  // null when that cannot be known from colours alone.
  const background = (el) => {
    const r = el.getBoundingClientRect();
    const stack = document.elementsFromPoint(r.left + r.width / 2, r.top + r.height / 2);
    if (stack[0] !== el && !el.contains(stack[0])) return null;
    for (let e = el; e; e = e.parentElement) {
      const s = getComputedStyle(e);
      if (Number(s.opacity) < 1 || s.filter !== "none" || s.mixBlendMode !== "normal") return null;
    }
    const layers = [];
    for (const e of stack) {
      const s = getComputedStyle(e);
      if (s.backgroundImage !== "none") return null;
      for (const pseudo of ["::before", "::after"]) {
        const p = getComputedStyle(e, pseudo);
        if (p.content !== "none" && painted(p)) return null;
      }
      const c = rgba(s.backgroundColor);
      if (c && c[3] > 0) { layers.push(c); if (c[3] >= 1) return layers.reduceRight((under, top) => over(top, under), [255, 255, 255]); }
    }
    // Nothing opaque: the canvas, white unless the page asks for dark.
    if (getComputedStyle(document.documentElement).colorScheme.includes("dark")) return null;
    return layers.reduceRight((under, top) => over(top, under), [255, 255, 255]);
  };
  let read = 0;
  for (const el of all) {
    if (found.length >= MAX || read >= 1000) break;
    const own = [...el.childNodes].filter((n) => n.nodeType === 3).map((n) => n.textContent).join("").trim();
    if (!own || !shown(el) || el.closest(":disabled, [aria-disabled=true]")) continue;
    read++;
    const s = getComputedStyle(el);
    const fg = rgba(s.color);
    const bg = fg && background(el);
    if (!bg) continue;
    const [a, b] = [lum(over(fg, bg)), lum(bg)];
    const ratio = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
    const size = parseFloat(s.fontSize);
    const large = size >= 24 || (size >= 18.66 && Number(s.fontWeight) >= 700);
    const need = large ? 3 : 4.5;
    if (ratio < need) add("color-contrast", el, ratio.toFixed(2) + " (needs " + need + "): " + own);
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
