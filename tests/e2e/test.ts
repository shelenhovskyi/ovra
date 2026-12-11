import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { basename } from "node:path";
import { test as base, type ConsoleMessage, expect, type Locator, type Page } from "@playwright/test";
import type { AxeResults, RunOptions } from "axe-core";
import { controlsOutOfBox } from "./boxed";
import { offCentreIcons } from "./centred";
import { startSharedDaemon } from "./daemon";
import { contentAtEdge, PADDED } from "./edges";
import { crampedButtons, crampedPills } from "./insets";
import { scrollingHeaders } from "./pinned";
import { coveredRows, overlappingRows } from "./rows";

// The desktop window runs with Tauri's `freezePrototype` (app/tauri.conf.json),
// so every page here does too: code that assigns a property Object.prototype
// already has (`obj.toString = f`) throws there and blanks the window, while a
// plain browser lets it pass. Uncaught page errors fail the test for the same
// reason: in the window nothing else would show them; so do Svelte's runtime warnings.
export const test = base.extend<object, { daemon: string }>({
  // One daemon per worker, started before the worker's first test: a page
  // gets the events of every project its daemon holds, so a worker's pages
  // do not also handle the other workers' agents, approvals and toasts.
  daemon: [
    // biome-ignore lint/correctness/noEmptyPattern: Playwright reads which fixtures a fixture needs from this pattern.
    async ({}, use) => {
      const { url, stop } = await startSharedDaemon();
      process.env.OVRA_URL = url;
      await use(url);
      stop();
    },
    { scope: "worker", auto: true },
  ],
  // The worker's tests share one context and page (`reuseContext` in
  // playwright.config.ts): Playwright resets storage, init scripts, routes,
  // the clock and emulation between tests; what it leaves is reset here.
  context: async ({ context, browserName }, use) => {
    await context.addInitScript(() => Object.freeze(Object.prototype));
    // Playwright's WebKit turns on scroll anchoring, which Safari 26 and so
    // the macOS app's window do not have yet: turned off, as on a Mac.
    if (browserName === "webkit")
      await context.addInitScript(() =>
        document.addEventListener("DOMContentLoaded", () => {
          const style = document.createElement("style");
          style.textContent = "* { overflow-anchor: none !important; }";
          document.head.append(style);
        }),
      );
    await use(context);
    await context.clearPermissions();
  },
  page: async ({ page }, use) => {
    // Turning light or dark fades the colours for 0.3 s (ui/src/shell/scheme-fade.ts):
    // a test measures them once they settled. The page takes the new media
    // within a frame or two; the fade's transitions are then finished at once.
    const original = page.emulateMedia;
    const emulate = original.bind(page);
    page.emulateMedia = async (options) => {
      await emulate(options);
      await page.waitForFunction(() => {
        const root = document.documentElement;
        const frames = window as unknown as { e2eFadeFrames?: number };
        frames.e2eFadeFrames = (frames.e2eFadeFrames ?? 0) + 1;
        if (!root.hasAttribute("data-scheme-fade") && frames.e2eFadeFrames < 3) return false;
        delete frames.e2eFadeFrames;
        for (const fade of document.getAnimations()) if (fade instanceof CSSTransition) fade.finish();
        root.removeAttribute("data-scheme-fade");
        return true;
      });
    };
    const errors: string[] = [];
    // WebKit reports a ResizeObserver whose callback changed a size as an
    // uncaught error; the notifications come in the next frame, as the spec
    // says, and Chromium reports the same thing to no one. Not a bug.
    const pageError = (error: Error) => {
      if (!error.message.startsWith("ResizeObserver loop completed with undelivered notifications"))
        errors.push(error.message);
    };
    page.on("pageerror", pageError);
    // Svelte's runtime warnings (a derived read after its owner was destroyed, state changed
    // inside a derived, ...) point at bugs that show only as stale or wrong state.
    const svelte: string[] = [];
    const consoleMessage = (message: ConsoleMessage) => {
      if (message.text().includes("svelte.dev/e/")) svelte.push(message.text());
    };
    page.on("console", consoleMessage);
    await use(page);
    // Whatever conversation a test leaves on screen: no line over another, of any two kinds (rows.ts), measured
    // with nothing under the pointer or focused, so what shows on hover counts as hidden.
    let overlapping: string[] = [];
    if (!page.isClosed())
      overlapping = await page.mouse
        .move(0, 0)
        .then(() => page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur()))
        .then(() => page.evaluate(overlappingRows, true))
        .catch(() => []);
    // Nor anything placed around a conversation over the lines it shows (a pill over its end).
    let covered: string[] = [];
    if (!page.isClosed()) covered = await page.evaluate(coveredRows).catch(() => []);
    page.emulateMedia = original;
    page.off("pageerror", pageError);
    page.off("console", consoleMessage);
    // The tab keeps its session storage across tests.
    if (!page.isClosed()) await page.evaluate(() => sessionStorage.clear()).catch(() => {});
    expect(errors, "uncaught errors in the page").toEqual([]);
    expect(overlapping, "conversation lines over each other").toEqual([]);
    expect(covered, "something laid over conversation lines").toEqual([]);
    expect(svelte, "Svelte runtime warnings in the page").toEqual([]);
  },
});

export { expect };

/**
 * Clicks a button that counts a press only a moment after what it confirms
 * last changed (approvals, project trust), by moving the page's clock on
 * instead of waiting for it. The page must have run `page.clock.install()`
 * before it loaded. Moves the clock again while something new keeps arriving.
 */
export async function clickWhenArmed(
  page: Page,
  button: Locator,
  { goOn = false }: { goOn?: boolean } = {},
): Promise<void> {
  await expect(async () => {
    await page.clock.fastForward(600);
    await expect(button).toHaveAttribute("aria-disabled", "false", { timeout: 100 });
  }).toPass({ intervals: [0] });
  await button.click();
  if (goOn) await pastResult(page, button);
}

/**
 * An answered request stands as a result line ("Allowed once.") for
 * RESULT_MS (ui/src/task/footer.ts) before what waits next takes its place.
 * Its timer starts once the core took the answer, when `answered` (the
 * request's button or box) goes; then the page's clock moves past it
 * instead of waiting. The page must have run `page.clock.install()`.
 */
export async function pastResult(page: Page, answered: Locator): Promise<void> {
  await expect(answered).toBeHidden();
  await page.clock.fastForward(600);
}

/**
 * Opens the Look window (owner, 2026-12-08) from "Ready to look at" at the end of the conversation in
 * `within`, the open task's page by default; returns the window.
 */
export async function lookAt(page: Page, within?: Locator): Promise<Locator> {
  const where = within ?? page.getByRole("main", { name: "Task" });
  await where.getByTestId("ready-look").click();
  const look = page.getByTestId("look");
  await expect(look).toBeVisible();
  return look;
}

/** Closes the Look window when it is still open (a decision in it goes on to the next task). */
export async function closeLook(page: Page): Promise<void> {
  const look = page.getByTestId("look");
  if (await look.isVisible()) await page.keyboard.press("Escape");
  await expect(look).toBeHidden();
}

/** A shortcut as the UI labels it on this OS: `⌥P` on a Mac, `Alt+P` elsewhere. */
export function shortcutLabel(text: string): string {
  if (process.platform !== "darwin") return text;
  const parts = text.split("+");
  const key = parts.pop() ?? "";
  const symbols: Record<string, string> = { Ctrl: "⌃", Alt: "⌥", Shift: "⇧", Meta: "⌘" };
  return (
    ["Ctrl", "Alt", "Shift", "Meta"]
      .filter((m) => parts.includes(m))
      .map((m) => symbols[m])
      .join("") + key
  );
}

/** The shared daemon's URL, from globalSetup. */
function daemonUrl(): string {
  const url = process.env.OVRA_URL;
  if (!url) throw new Error("OVRA_URL is not set; globalSetup did not run");
  return url;
}

/** Calls the daemon over its WebSocket, one call after another; resolves with each call's data. */
export async function callCore(url: string, calls: { method: string; params: unknown }[]): Promise<unknown[]> {
  const { host, searchParams } = new URL(url);
  const socket = new WebSocket(`ws://${host}/ws?token=${encodeURIComponent(searchParams.get("token") ?? "")}`);
  try {
    await new Promise((ok, fail) => {
      socket.addEventListener("open", ok, { once: true });
      socket.addEventListener("error", fail, { once: true });
    });
    const answers: unknown[] = [];
    for (const [n, { method, params }] of calls.entries()) {
      answers.push(
        await new Promise((ok, fail) => {
          const listen = (event: MessageEvent) => {
            const frame = JSON.parse(String(event.data)) as {
              id?: number;
              result?: { data: unknown };
              error?: unknown;
            };
            if (frame.id !== n + 1) return;
            socket.removeEventListener("message", listen);
            if (frame.result) ok(frame.result.data);
            else fail(new Error(`${method} failed: ${JSON.stringify(frame.error)}`));
          };
          socket.addEventListener("message", listen);
          socket.send(JSON.stringify({ id: n + 1, method, params }));
        }),
      );
    }
    return answers;
  } finally {
    socket.close();
  }
}

/** Opens the folder `dir` from the start screen by typing its path, as a person would, without a first task. */
export async function openByPath(page: Page, dir: string): Promise<void> {
  const start = page.getByTestId("project-list");
  await start.getByRole("button", { name: "Type a path instead" }).click();
  await start.getByRole("textbox", { name: "Folder path" }).fill(dir);
  await start.getByRole("button", { name: "Open", exact: true }).click();
  await skipFirstTask(page);
}

/**
 * Opens the project just chosen without a first task: the new window's first
 * run (no project known yet) offers one before the project opens.
 */
export async function skipFirstTask(page: Page): Promise<void> {
  const skip = page.getByRole("button", { name: /^Open the .* without a task$/ });
  await expect(skip.or(page.getByTestId("project-name"))).toBeVisible();
  if (await skip.isVisible()) await skip.click();
}

/** Adds `root` to the daemon's projects over its WebSocket; resolves with the project's id. */
async function addProject(url: string, root: string): Promise<string> {
  const [project] = await callCore(url, [{ method: "projects.add", params: { root } }]);
  const id = (project as { id: string }).id;
  // Tests start from the strictest policy, not the level the core suggests
  // for this computer (core tests cover the suggestion).
  await callCore(url, [{ method: "policy.set", params: { project: id, policy: { rules: [] } } }]);
  return id;
}

/**
 * The stored state of the project `page` has open, as the next load reads it.
 * The UI saves it a moment after each change; poll it before a reload that
 * should bring a change back.
 */
export async function projectState(page: Page, url = daemonUrl()): Promise<Record<string, unknown>> {
  const id = await page.evaluate(() => localStorage.getItem("ovra.project"));
  const [state] = await callCore(url, [{ method: "projects.get_state", params: { id } }]);
  return state as Record<string, unknown>;
}

/**
 * Stops every agent session of the project `page` has open. The daemon is
 * shared, and the approvals of every project reach every page: an agent left
 * running could ask again during a later test, whose card would then not be
 * the one on screen.
 */
export async function stopAgents(_page: Page, url = daemonUrl()): Promise<void> {
  // Every project's, not only the window's: a test that starts agents in several projects (the rail,
  // groups, list-select) would otherwise leave them running or waiting in this worker's core, holding
  // agent slots and Needs you items for the tests after it (their parts then queued and asked late).
  const [projects] = (await callCore(url, [{ method: "projects.list", params: undefined }])) as { id: string }[][];
  const lists = (await callCore(
    url,
    (projects ?? []).map((p) => ({ method: "agents.list", params: { project: p.id } })),
  )) as { id: string; status: { state: string } }[][];
  const running = lists.flat().filter((s) => !["stopped", "failed"].includes(s.status.state));
  await callCore(
    url,
    running.map((s) => ({ method: "agents.stop", params: { session: s.id } })),
  );
}

/**
 * Loads the page with `dir` open as its project, the way a reload opens the
 * project of the last visit: about 0.1 s faster than the start page's form,
 * which tests of that form (tree.spec.ts, shell.spec.ts) still use.
 */
export async function loadProject(
  page: Page,
  dir: string,
  url = daemonUrl(),
  { side }: { side?: SideAt } = {},
): Promise<void> {
  const id = await addProject(url, dir);
  // Only on the first load: a later reload opens what the test left open.
  await page.addInitScript(
    ({ project, side }) => {
      if (sessionStorage.getItem("e2e.project")) return;
      sessionStorage.setItem("e2e.project", project);
      localStorage.setItem("ovra.project", project);
      // The window's one side (ui/src/side/model.ts); a project opens on the Coordinator.
      if (side) localStorage.setItem("ovra.side", JSON.stringify({ open: true, scope: "project", ...side }));
    },
    { project: id, side },
  );
  await page.goto(url);
  await expect(page.getByRole("button", { name: `Project ${basename(dir)}, switch project` })).toBeVisible();
}

/** Where the new window's side shows: its tab and its width (Side beside the centre; Full over the window). */
export type SideAt = {
  tab: "changes" | "files" | "git" | "terminal" | "commands" | "preview" | "logs" | "activity";
  width: "side" | "full";
};

/**
 * The new window's side, opened on `tab` (its button on the rail) at `width`
 * if it is not there yet: the way to the project's files, editor, git,
 * terminals and servers. Resolves with the element that holds the side's body.
 */
export async function openSide(page: Page, { tab, width }: SideAt): Promise<Locator> {
  const slot = page.getByTestId("side");
  const button = page.getByTestId(`side-tab-${tab}`);
  // The open one's button would close the side.
  if (!(await slot.isVisible()) || (await button.getAttribute("aria-selected")) !== "true") await button.click();
  // No expand button (owner, 2026-12-08): Full is Mod+Shift+Enter, or the top bar's part switches.
  if (width === "full") await page.keyboard.press("ControlOrMeta+Shift+Enter");
  else if (await page.getByTestId("side-over").isVisible())
    await page
      .getByTestId("side-over")
      .getByRole("button", { name: /^Back to/ })
      .click();
  return width === "side" ? slot : page.getByTestId("side-over");
}

/**
 * One check of `expectAccessible`: `click` (a CSS selector) is clicked in
 * the page, then the check waits for `ready` to match before axe runs. Steps
 * run in one call into the page, without a round trip each.
 */
export type AxeStep = {
  name: string;
  click?: string;
  ready?: string;
  /** false: the step only goes somewhere, for the next step to check. */
  check?: false;
};

/** axe-core's script, put into a page the first time it is checked. */
const axeSource = readFileSync(createRequire(import.meta.url).resolve("axe-core/axe.min.js"), "utf8");

/**
 * Fails when axe finds accessibility problems on the page as it is now (WCAG
 * 2.2 A and AA plus axe's best practices), in the colour scheme and contrast
 * the page emulates. Each problem is listed with the elements it was found on.
 * `within` (a CSS selector) checks only that part of the page, which is faster
 * where the rest was checked already. It also fails on a title or Close/Hide
 * button that scrolls away with the content under it (pinned.ts) and, at
 * every step, on a control that sticks out of the box drawn around it
 * (boxed.ts), text stuck to its island's edge (edges.ts) or a button label
 * cramped against its capsule's ends, or a file pill's icon or name against
 * its ground's (insets.ts), or an icon-only button's icon off its middle or
 * wider than its room (centred.ts): cheap looks on
 * every screen axe already visits.
 */
/**
 * The focused element, when it is a place the focus lands on and no control, and draws a ring:
 * a frame round a whole view (owner, 2026-12-11). A `tabindex="-1"` place never rings; a scroll
 * area that is a tab stop (`data-region`) rings only when the Tab key brought the focus
 * (ui/src/kit/focus-by.ts, theme.css, scripts/check_focus_regions.py).
 */
function framedFocus(): string[] {
  const el = document.activeElement;
  if (!(el instanceof HTMLElement) || !el.matches(":focus-visible")) return [];
  const items =
    'a, button, input, select, textarea, summary, [role="button"], [role="link"], [role^="menuitem"], [role="option"], ' +
    '[role="treeitem"], [role="tab"], [role="radio"], [role="checkbox"], [role="switch"], [role="slider"], [role="gridcell"], [role="row"]';
  const tabbed = document.documentElement.hasAttribute("data-focus-tab");
  const place = el.hasAttribute("data-region") ? !tabbed : el.getAttribute("tabindex") === "-1" && !el.matches(items);
  if (!place) return [];
  const cs = getComputedStyle(el);
  const outlined = cs.outlineStyle !== "none" && Number.parseFloat(cs.outlineWidth) > 0;
  // A ring drawn as a shadow: an inset one 2 px or more wide (a 1 px one is the box's own edge).
  const inset = cs.boxShadow
    .split(/,(?![^(]*\))/)
    .some((part) => part.includes("inset") && Number.parseFloat(part.match(/(-?[\d.]+)px/g)?.[3] ?? "0") >= 2);
  if (!outlined && !inset) return [];
  const name = el.getAttribute("aria-label") ?? el.dataset.testid ?? el.className;
  return [
    `<${el.tagName.toLowerCase()}> ${name}: ${outlined ? `outline ${cs.outlineWidth}` : `box-shadow ${cs.boxShadow}`}`,
  ];
}

/** The focus stands on no frame round a view (framedFocus). */
export async function expectNoFrame(page: Page, where: string): Promise<void> {
  expect(await page.evaluate(framedFocus), `a focus ring round a view ${where}`).toEqual([]);
}

export async function expectAccessible(
  page: Page,
  where: string,
  within?: string,
  steps: AxeStep[] = [{ name: "" }],
): Promise<void> {
  if (!(await page.evaluate(() => "axe" in window))) {
    await page.evaluate(axeSource);
    await page.evaluate(`window.ovraOutOfBox = ${controlsOutOfBox}`);
    await page.evaluate(`window.ovraAtEdge = ${contentAtEdge}`);
    await page.evaluate(`window.ovraCramped = ${crampedButtons}`);
    await page.evaluate(`window.ovraPills = ${crampedPills}`);
    await page.evaluate(`window.ovraOffCentre = ${offCentreIcons}`);
  }
  const options: RunOptions = {
    runOnly: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"],
    // The panel splitters sit between the landmarks, as grid cells of their
    // own; each is a labelled separator, so a screen reader still finds it.
    rules: { region: { enabled: false } },
    resultTypes: ["violations"],
  };
  const { found: violations, boxed } = await page.evaluate(
    async ({ given, within, steps, padded }) => {
      const { axe, ovraOutOfBox, ovraAtEdge, ovraCramped, ovraPills, ovraOffCentre } = window as unknown as {
        axe: { run: (context: Document | Element, options: RunOptions) => Promise<AxeResults> };
        ovraOutOfBox: typeof controlsOutOfBox;
        ovraAtEdge: typeof contentAtEdge;
        ovraCramped: typeof crampedButtons;
        ovraPills: typeof crampedPills;
        ovraOffCentre: typeof offCentreIcons;
      };
      // axe settles each rule on a zero-delay timer. Under the page clock of
      // `page.clock.install()` those fire one after another, about 0.4 s per
      // run on an agent screen; a message is a task of its own that the clock
      // does not hold. Pages without the clock keep the browser's timers.
      const timer = window.setTimeout;
      const clocked = !/\[native code\]/.test(Function.prototype.toString.call(timer));
      const channel = new MessageChannel();
      const due: (() => void)[] = [];
      channel.port1.onmessage = () => due.shift()?.();
      if (clocked)
        window.setTimeout = ((handler: TimerHandler, delay?: number, ...args: unknown[]) => {
          if (delay || typeof handler !== "function") return timer(handler, delay, ...args);
          due.push(() => handler(...args));
          channel.port2.postMessage(null);
          return 0;
        }) as typeof window.setTimeout;
      const found: { step: string; id: string; impact: unknown; help: string; nodes: unknown[] }[] = [];
      const boxed: string[] = [];
      // The clock holds animation frames too; a message is not held.
      const later = () =>
        new Promise<void>((done) => {
          if (!clocked) return requestAnimationFrame(() => done());
          due.push(done);
          channel.port2.postMessage(null);
        });
      try {
        for (const step of steps) {
          if (step.click) {
            const target = document.querySelector<HTMLElement>(step.click);
            if (!target) throw new Error(`nothing matches ${step.click}`);
            target.click();
          }
          for (let tries = 0; step.ready && !document.querySelector(step.ready); tries++) {
            if (tries > (clocked ? 100_000 : 600)) throw new Error(`${step.ready} did not show after ${step.click}`);
            await later();
          }
          if (step.check === false) continue;
          const context = within ? document.querySelector(within) : document;
          if (!context) throw new Error(`nothing matches ${within}`);
          const { violations } = await axe.run(context, given);
          for (const { id, impact, help, nodes } of violations)
            found.push({ step: step.name, id, impact, help, nodes: nodes.map((n) => n.target) });
          for (const o of ovraOutOfBox(within))
            boxed.push(`${step.name ? `${step.name}: ` : ""}${o.control} out of ${o.box} by ${o.by}px`);
          for (const e of ovraAtEdge(padded, within))
            boxed.push(`${step.name ? `${step.name}: ` : ""}${e.what} ${e.gap}px from the edge of ${e.island}`);
          for (const c of ovraCramped(within ?? null))
            boxed.push(`${step.name ? `${step.name}: ` : ""}${c.what} ${c.left}px / ${c.right}px from its ends`);
          for (const c of ovraPills(within ?? null))
            boxed.push(
              `${step.name ? `${step.name}: ` : ""}${c.what} cramped: icon ${c.left}px in, name ${c.right}px from the end`,
            );
          for (const c of ovraOffCentre(within ?? null))
            boxed.push(
              `${step.name ? `${step.name}: ` : ""}${c.what} icon off its middle by ${c.x}px across, ${c.y}px down${c.room ? `, ${c.room}px wider than its room` : ""}`,
            );
        }
      } finally {
        window.setTimeout = timer;
        channel.port1.close();
      }
      return { found, boxed };
    },
    { given: options, within, steps, padded: PADDED },
  );
  const found = violations.map(
    (v) =>
      `${v.step ? `${v.step}: ` : ""}${v.id} (${v.impact}): ${v.help}\n${(v.nodes as string[][]).map((target) => `    ${target.join(" ")}`).join("\n")}`,
  );
  expect(found, `accessibility problems ${where}`).toEqual([]);
  expect(boxed, `controls out of their box or at its edge ${where}`).toEqual([]);
  const scrolling = await page.evaluate(scrollingHeaders, within ?? null);
  expect(scrolling, `headers that scroll with their content ${where}`).toEqual([]);
  await expectNoFrame(page, where);
}
