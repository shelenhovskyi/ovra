// What the harsh-data script (harsh-list.ts) uses: long titles, calls to the core, and the measuring of a
// screen: the window never scrolls, nothing spills out of its island or the
// window, nothing covers a control or a line of text, cut text has an
// ellipsis and its whole text in a tooltip, short labels stay on one line.

import { writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Session } from "./run.ts";

export type Page = Session["page"];
export type Finding = { screen: string; check: string; what: string };

/** A title of exactly 90 characters that starts with `start`. */
export function title(start: string, n: number): string {
  const text = `${start} ${n}: move the notification settings of the customer portal into the shared billing integration package and keep every old link working`;
  return text.slice(0, 90);
}

/** Calls the core straight over its WebSocket, as another client would. */
export async function call(url: string, method: string, params?: unknown): Promise<unknown> {
  const target = new URL(url);
  const ws = new WebSocket(`ws://${target.host}/ws?token=${target.searchParams.get("token")}`);
  return new Promise((ok, fail) => {
    ws.onopen = () => ws.send(JSON.stringify(params === undefined ? { id: 1, method } : { id: 1, method, params }));
    ws.onmessage = (m) => {
      const frame = JSON.parse(String(m.data));
      if (frame.id !== 1) return;
      ws.close();
      if (frame.error) fail(new Error(`${method}: ${frame.error.message}`));
      else ok(frame.result?.data);
    };
    ws.onerror = () => fail(new Error(`cannot reach the core for ${method}`));
  });
}

export async function until<T>(what: string, get: () => Promise<T | undefined>, ms = 15000): Promise<T> {
  const end = Date.now() + ms;
  for (;;) {
    const value = await get();
    if (value !== undefined) return value;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 100));
  }
}

/** Everything the checks look at, measured in the page. */
export async function measure(page: Page, islandSelector: string): Promise<{ check: string; what: string }[]> {
  await page.evaluate(() => document.fonts.ready);
  return page.evaluate((islandSelector) => {
    const out: { check: string; what: string }[] = [];
    const W = innerWidth;
    const H = innerHeight;
    const name = (el: Element): string => {
      const text = (el.getAttribute("aria-label") ?? el.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, 40);
      const cls = typeof el.className === "string" && el.className ? `.${el.className.trim().split(/\s+/)[0]}` : "";
      const id = el.getAttribute("data-testid") ? `[data-testid=${el.getAttribute("data-testid")}]` : "";
      return `${el.tagName.toLowerCase()}${id}${cls} "${text}"`;
    };
    const shown = (el: Element): boolean => {
      if (el.closest("[inert], [hidden], [aria-hidden=true]")) return false;
      if (!el.checkVisibility({ contentVisibilityAuto: true, opacityProperty: true, visibilityProperty: true }))
        return false;
      const r = el.getBoundingClientRect();
      // Visually hidden text for screen readers is 1 px on purpose.
      return r.width > 1 && r.height > 1;
    };
    /** The part of the element that is not clipped away by its ancestors. */
    const visible = (el: Element): DOMRect | null => {
      const r = el.getBoundingClientRect();
      let [l, t, rr, b] = [r.left, r.top, r.right, r.bottom];
      for (let a = el.parentElement; a; a = a.parentElement) {
        const cs = getComputedStyle(a);
        if (cs.overflowX !== "visible" || cs.overflowY !== "visible" || cs.contain.includes("paint")) {
          const ar = a.getBoundingClientRect();
          if (cs.overflowX !== "visible") [l, rr] = [Math.max(l, ar.left), Math.min(rr, ar.right)];
          if (cs.overflowY !== "visible") [t, b] = [Math.max(t, ar.top), Math.min(b, ar.bottom)];
        }
        if (cs.position === "fixed") break;
      }
      return rr - l > 0.5 && b - t > 0.5 ? new DOMRect(l, t, rr - l, b - t) : null;
    };

    // 1. The window itself never scrolls.
    const doc = document.scrollingElement ?? document.documentElement;
    if (doc.scrollWidth > W + 1) out.push({ check: "window-scrolls", what: `sideways by ${doc.scrollWidth - W}px` });
    if (doc.scrollHeight > H + 1) out.push({ check: "window-scrolls", what: `down by ${doc.scrollHeight - H}px` });

    const all = [...document.querySelectorAll("body *")].filter(shown);
    const islands = [...document.querySelectorAll(islandSelector)].filter(shown);
    const ownText = (el: Element): boolean =>
      [...el.childNodes].some((n) => n.nodeType === Node.TEXT_NODE && (n.textContent ?? "").trim() !== "");

    for (const el of all) {
      // A control is never cut off by a box that clips without scrolling (pushed out of a header).
      if (el.matches("button, input, textarea, select, [role=button], [role=tab]")) {
        const r = el.getBoundingClientRect();
        for (let a = el.parentElement; a; a = a.parentElement) {
          const acs = getComputedStyle(a);
          if (acs.overflowX === "visible" && acs.overflowY === "visible") continue;
          // A list that scrolls shows the rest when scrolled.
          if (/auto|scroll/.test(`${acs.overflowX} ${acs.overflowY}`)) break;
          const ar = a.getBoundingClientRect();
          const over = Math.max(ar.left - r.left, r.right - ar.right, ar.top - r.top, r.bottom - ar.bottom);
          if (over > 1)
            out.push({
              check: "clipped-control",
              what: `${name(el)} cut by ${name(a).slice(0, 40)} by ${Math.round(over)}px`,
            });
          break;
        }
      }
      const v = visible(el);
      if (!v) continue;
      const leaf = ownText(el) || el.matches("button, input, textarea, select, [role=button], [role=tab], svg");
      // 2. Nothing shown spills out of the window or its island.
      if (leaf && (v.right > W + 0.5 || v.bottom > H + 0.5 || v.left < -0.5))
        out.push({
          check: "spills-window",
          what: `${name(el)} at ${Math.round(v.left)},${Math.round(v.top)} ${Math.round(v.width)}x${Math.round(v.height)}`,
        });
      const island = islands.findLast((i) => i.contains(el) && i !== el);
      if (leaf && island) {
        const ir = island.getBoundingClientRect();
        const over = Math.max(ir.left - v.left, v.right - ir.right, ir.top - v.top, v.bottom - ir.bottom);
        if (over > 1)
          out.push({
            check: "spills-island",
            what: `${name(el)} out of ${name(island).slice(0, 40)} by ${Math.round(over)}px`,
          });
      }
      // 3. Cut text: with an ellipsis and its whole text in a tooltip.
      const cs = getComputedStyle(el);
      if (ownText(el) && cs.overflowX !== "visible" && el.scrollWidth > el.clientWidth + 1) {
        const holder = el.closest("[title], [data-tip]");
        const tip = holder?.getAttribute("title") ?? holder?.getAttribute("data-tip") ?? "";
        const text = (el.textContent ?? "").trim();
        if (cs.textOverflow !== "ellipsis") out.push({ check: "cut-no-ellipsis", what: name(el) });
        else if (!tip.replace(/\s+/g, " ").includes(text.slice(0, 20)))
          out.push({ check: "cut-no-tooltip", what: name(el) });
      }
      // ...and text never runs out of a box that does not clip it (it would lie over its neighbours).
      if (
        ownText(el) &&
        cs.overflowX === "visible" &&
        cs.display !== "inline" &&
        el.clientWidth > 0 &&
        el.scrollWidth > el.clientWidth + 1
      )
        out.push({ check: "text-overflows", what: `${name(el)} by ${el.scrollWidth - el.clientWidth}px` });
      // 4. Short labels stay on one line.
      if (
        el.matches("button, [role=tab], .btn, [class*=word], [class*=chip], [class*=badge], .count") &&
        (el.textContent ?? "").trim().length <= 24
      ) {
        for (const node of el.childNodes) {
          if (node.nodeType !== Node.TEXT_NODE || !(node.textContent ?? "").trim()) continue;
          const range = document.createRange();
          range.selectNodeContents(node);
          const lines = new Set([...range.getClientRects()].map((r) => Math.round(r.top))).size;
          if (lines > 1) out.push({ check: "label-wraps", what: `${name(el)} on ${lines} lines` });
        }
      }
    }

    // 5. Nothing covers a control or a line of text, except what it sits in.
    for (const el of all) {
      if (!(ownText(el) || el.matches("button, input, textarea, [role=button], [role=tab], a[href]"))) continue;
      const v = visible(el);
      if (!v || v.width < 4 || v.height < 4) continue;
      for (const [fx, fy] of [
        [0.5, 0.5],
        [0.1, 0.5],
        [0.9, 0.5],
      ]) {
        const x = v.left + v.width * fx;
        const y = v.top + v.height * fy;
        if (x < 0 || y < 0 || x >= W || y >= H) continue;
        const top = document.elementFromPoint(x, y);
        if (!top || el.contains(top) || top.contains(el)) continue;
        // A sticky header over rows scrolled under it is how a list scrolls.
        let sticky = false;
        for (let a: Element | null = top; a; a = a.parentElement)
          if (getComputedStyle(a).position === "sticky") sticky = true;
        if (sticky) continue;
        // Runs of text in one line (a highlighted line of code) touch at their glyphs' edges.
        if (
          top.parentElement === el.parentElement &&
          getComputedStyle(top).display === "inline" &&
          getComputedStyle(el).display === "inline"
        )
          continue;
        // A layer over the window (a dialog, the side over the window) hides what is under it on purpose.
        const layer = top.closest(
          "[role=dialog], [role=menu], [role=listbox], .menu, .popover, .scrim, .backdrop, [data-testid=side-over]",
        );
        if (layer && !layer.contains(el)) continue;
        // A splitter's hit area straddles the edge it moves, drawing nothing over what it covers.
        if (top.closest("[role=separator]")) continue;
        // A toast has to lie over something for a few seconds: over text it may, never over a control.
        const control = el.matches("button, input, textarea, [role=button], [role=tab], a[href]");
        if (!control && top.closest("[data-testid=notifications], [data-testid=approvals-banner]")) continue;
        out.push({ check: "covered", what: `${name(el)} under ${name(top)}` });
        break;
      }
    }
    return out;
  }, islandSelector);
}

/** Writes the findings to <out>/findings.json and the log: the same thing on several screens is one finding. */
export function report(session: Session, out: string, found: Finding[]): void {
  const merged = new Map<string, { check: string; what: string; screens: string[] }>();
  for (const f of found) {
    const key = `${f.check} ${f.what.replace(/\d+(\.\d+)?/g, "#")}`;
    const entry = merged.get(key) ?? { check: f.check, what: f.what, screens: [] };
    entry.screens.push(f.screen);
    merged.set(key, entry);
  }
  const list = [...merged.values()].sort((a, b) => a.check.localeCompare(b.check));
  writeFileSync(join(out, "findings.json"), `${JSON.stringify(list, null, 2)}\n`);
  for (const f of list)
    session.note(`finding ${f.check}: ${f.what} (${f.screens.length}: ${f.screens.slice(0, 4).join(", ")})`);
  console.log(`${list.length} findings in ${join(out, "findings.json")}`);
  for (const f of list) console.log(`- ${f.check}: ${f.what} [${f.screens.length} screens]`);
}
