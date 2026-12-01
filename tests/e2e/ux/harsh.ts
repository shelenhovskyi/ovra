// The new board (redesign phase 2, I3) with data that breaks layouts:
//
//   just ux tests/e2e/ux/harsh.ts --fixtures harsh
//
// 25 tasks with 90-character titles, a 50-character project name, a project
// of 1,600 files, a 400-character command without spaces, an agent message
// with a wide code block and a table, a review of 30 files. Every screen is
// measured at 1100x700, 1280x720 and 1440x900 in dark and light: the window
// never scrolls, nothing spills out of its island or the window, nothing
// covers a control or a line of text, text that is cut is cut with its whole
// text in a tooltip, short labels stay on one line, and column 1 does not
// move when a sheet opens or an approval is answered.
//
// Findings go to <out>/findings.json and the session log, screenshots to
// <out>/<size>-<theme>-<screen>.png. Not part of `just e2e` or its budget.

import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import type { Session } from "./run.ts";

type Page = Session["page"];
type Finding = { screen: string; check: string; what: string };

const SIZES = [
  { width: 1100, height: 700 },
  { width: 1280, height: 720 },
  { width: 1440, height: 900 },
] as const;

/** A title of exactly 90 characters that starts with `start`. */
function title(start: string, n: number): string {
  const text = `${start} ${n}: move the notification settings of the customer portal into the shared billing integration package and keep every old link working`;
  return text.slice(0, 90);
}

/** Calls the core straight over its WebSocket, as another client would. */
async function call(url: string, method: string, params?: unknown): Promise<unknown> {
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

type Pending = { id: string; session: string; cwd?: string; tool: string };

async function until<T>(what: string, get: () => Promise<T | undefined>, ms = 15000): Promise<T> {
  const end = Date.now() + ms;
  for (;;) {
    const value = await get();
    if (value !== undefined) return value;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 100));
  }
}

/** Starts the tasks: finished ones, ones waiting for approval, one result of 30 files to review. */
async function seed(session: Session, project: string): Promise<void> {
  const { url } = session;
  await call(url, "agents.set_limit", { limit: 8 });
  const pending = async (): Promise<Pending[]> => (await call(url, "permissions.pending")) as Pending[];
  // The one to review: allow its command and its file, then 29 more files in its copy.
  const review = (await call(url, "orchestration.start", {
    project,
    prompt: title("Harsh review", 1),
    solo: true,
  })) as { workers: { session: string }[] };
  const worker = review.workers[0]?.session ?? "";
  let cwd = "";
  // "Edit files" (the default level) writes files in the task's copy without asking.
  for (const tool of ["Bash", "Write"]) {
    const request = await until(
      `${tool} approval`,
      async () => (await pending()).find((p) => p.session === worker && p.tool === tool),
      tool === "Write" ? 3000 : 15000,
    ).catch(() => undefined);
    if (!request) continue;
    cwd = request.cwd ?? cwd;
    await call(url, "permissions.answer", { id: request.id, decision: "allow" });
  }
  for (let i = 0; i < 29; i++) {
    const path = join(
      cwd,
      `packages/customer-portal-billing-integration-${String(i).padStart(2, "0")}/src/components/settings/notifications/very-long-component-name-${i}.svelte`,
    );
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, `<p>${i}</p>\n<p>changed by the agent, line ${i}</p>\n`);
  }
  session.note(`review copy ${cwd}`);
  // Finished tasks: they answer once and are stopped, a few at a time to stay under the limit.
  type Started = { workers: { session: string }[] };
  type Info = { id: string; status: { state: string } };
  for (let batch = 0; batch < 20; batch += 4) {
    const ids: string[] = [];
    for (let i = batch; i < batch + 4; i++) {
      const task = (await call(url, "orchestration.start", {
        project,
        prompt: title("Item", i + 1),
        solo: true,
      })) as Started;
      ids.push(task.workers[0]?.session ?? "");
    }
    await until("finished items", async () => {
      const list = (await call(url, "agents.list", { project })) as Info[];
      return ids.every((id) => list.find((s) => s.id === id)?.status.state === "idle") ? true : undefined;
    });
    for (const id of ids) await call(url, "agents.stop", { session: id });
  }
  // A task through the Coordinator: three parts, each waiting for an approval.
  await call(url, "orchestration.start", { project, prompt: title("Write the notes", 1) });
  // Tasks that wait for an approval of a 400-character command.
  for (let i = 0; i < 2; i++)
    await call(url, "orchestration.start", { project, prompt: title("Harsh", i + 2), solo: true });
  // A task that keeps working.
  await call(url, "orchestration.start", { project, prompt: title("Stream", 1), solo: true });
  session.note(`capacity ${JSON.stringify(await call(url, "agents.capacity", { project }))}`);
  session.note(
    `sessions ${JSON.stringify(((await call(url, "agents.list", { project })) as { title: string; status: unknown }[]).map((s) => [s.title.slice(0, 12), s.status]))}`,
  );
  session.note(`pending ${(await pending()).map((p) => p.tool).join(",")}`);
  // The two long commands; the Coordinator's parts write files without asking at "Edit files".
  await until("two approvals", async () => ((await pending()).length >= 2 ? true : undefined), 30000);
}

/** Everything the checks look at, measured in the page. */
async function measure(page: Page): Promise<{ check: string; what: string }[]> {
  await page.evaluate(() => document.fonts.ready);
  return page.evaluate(() => {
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
    const islands = [
      ...document.querySelectorAll(
        "header.bar, .board > section[data-column], .sheet-place:not([hidden]) > *, [role=dialog], .popover",
      ),
    ].filter(shown);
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
        // A toast has to lie over something for a few seconds: over text it may, never over a control.
        const control = el.matches("button, input, textarea, [role=button], [role=tab], a[href]");
        if (!control && top.closest("[data-testid=notifications]")) continue;
        out.push({ check: "covered", what: `${name(el)} under ${name(top)}` });
        break;
      }
    }
    return out;
  });
}

/** Where column 1's head, its first card and the Coordinator field are. */
async function anchors(page: Page): Promise<Record<string, string>> {
  return page.evaluate(() => {
    const at: Record<string, string> = {};
    const pick: [string, string][] = [
      ["column 1", ".board > section[data-column]:first-of-type > .head"],
      ["first card", ".board > section[data-column]:first-of-type [data-card]"],
      [
        "Coordinator field",
        "textarea[aria-label='New task for the Coordinator'], [aria-label='New task for the Coordinator']",
      ],
    ];
    for (const [key, selector] of pick) {
      const r = document.querySelector(selector)?.getBoundingClientRect();
      if (r) at[key] = `${Math.round(r.left)},${Math.round(r.top)} ${Math.round(r.width)}x${Math.round(r.height)}`;
    }
    return at;
  });
}

function moved(before: Record<string, string>, after: Record<string, string>): string[] {
  return Object.keys(before)
    .filter((k) => after[k] !== undefined && after[k] !== before[k])
    .map((k) => `${k} ${before[k]} -> ${after[k]}`);
}

export default async function harsh(session: Session): Promise<void> {
  const root = session.roots.harsh;
  if (!root) throw new Error("run with --fixtures harsh");
  const project = ((await call(session.url, "projects.add", { root })) as { id: string }).id;
  await seed(session, project);
  const out = dirname(await session.shot("seeded"));
  const found: Finding[] = [];

  for (const scheme of ["dark", "light"] as const) {
    for (const size of SIZES) {
      const context = await session.browser.newContext({ viewport: size, colorScheme: scheme });
      await context.addInitScript((id) => {
        localStorage.setItem("ovra.ui", "board");
        localStorage.setItem("ovra.project", id);
      }, project);
      const page = await context.newPage();
      page.on("pageerror", (e) => found.push({ screen: "page", check: "page-error", what: e.message }));
      const tag = `${size.width}-${scheme}`;
      const screen = async (label: string): Promise<void> => {
        await page.waitForTimeout(400);
        await page.screenshot({ path: join(out, `${tag}-${label}.png`) });
        for (const f of await measure(page)) found.push({ screen: `${tag}-${label}`, ...f });
      };
      try {
        await page.goto(session.url);
        await page.locator("[data-card]").filter({ hasText: "Harsh review 1:" }).waitFor({ timeout: 20000 });
        session.note(`${tag}: ${await page.locator("[data-card]").count()} cards`);
        await screen("board");
        const start = await anchors(page);

        // A task that ends while the board is in sight: its toast.
        const done = (await call(session.url, "orchestration.start", {
          project,
          prompt: title(`Item ${tag}`, 0),
          solo: true,
        })) as { workers: { session: string }[] };
        await page
          .getByText(/ is done/)
          .first()
          .waitFor({ timeout: 10000 })
          .catch(() => session.note(`${tag}: no toast`));
        await screen("toast");
        for (const w of done.workers) await call(session.url, "agents.stop", { session: w.session });

        // A task through the Coordinator, with its parts.
        await page.locator("[data-card]").filter({ hasText: "Write the notes 1:" }).first().click();
        await screen("parts");
        await page.keyboard.press("Escape");

        // The Needs you list.
        await page
          .getByTestId("top-bar")
          .getByRole("button", { name: /Needs you/ })
          .click();
        await screen("needs");
        await page.keyboard.press("Escape");

        // A task waiting for its 400-character command.
        await page.locator("[data-card]").filter({ hasText: "Harsh 2:" }).first().click();
        await page
          .locator(".sheet-place:not([hidden])")
          .getByRole("button", { name: /^Allow once/ })
          .first()
          .waitFor();
        await screen("approval");
        for (const m of moved(start, await anchors(page)))
          found.push({ screen: `${tag}-approval`, check: "moves", what: m });

        // The result of 30 files.
        await page.keyboard.press("Escape");
        await page.locator("[data-card]").filter({ hasText: "Harsh review 1:" }).first().click();
        const sheet = page.locator(".sheet-place:not([hidden])");
        await sheet.getByRole("tab", { name: /Review/ }).click();
        await sheet
          .getByText(/30 files/)
          .first()
          .waitFor({ timeout: 10000 })
          .catch(() => {});
        await screen("review");
        // The conversation with the long message.
        await sheet.getByRole("tab", { name: /Conversation/ }).click();
        await screen("conversation");
        await page.keyboard.press("Escape");

        // The whole project in Code.
        await page.getByTestId("open-code").click();
        await page.waitForTimeout(300);
        await screen("code");
        await page.keyboard.press("Escape");
        for (const m of moved(start, await anchors(page)))
          found.push({ screen: `${tag}-board-after`, check: "moves", what: m });
      } catch (err) {
        await page.screenshot({ path: join(out, `${tag}-failure.png`) });
        session.note(`cards: ${(await page.locator("[data-card]").allInnerTexts()).join(" | ")}`);
        throw err;
      }
      await context.close();
    }
  }

  // The same thing on several screens is one finding with a list of screens.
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
