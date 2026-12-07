import type { Locator, Page } from "@playwright/test";
import { expect, test } from "../test";

// The phone app's layout on the smallest common iPhone, with canned answers
// from the computer (no daemon state, so it runs beside any other test).
// Every screen: nothing wider than the screen (a wide table or code line
// scrolls in its own box), the last block clear of the tab bar or reply box,
// and each group's small title the same distance above its card and in line
// with the card's rows.
test.use({ viewport: { width: 375, height: 667 }, hasTouch: true, isMobile: true });

const now = Date.now();
const session = (id: string, title: string, state: string) => ({
  id,
  project: "p1",
  agent: "claude",
  mode: "worktree",
  status: { state },
  title,
  usage: {},
  resumable: false,
  billing: null,
  sandbox: null,
  sandbox_reported: true,
  account: null,
});
/** What an agent may well write: a status table with more columns than a phone has room for, a long command, a long path. */
const WIDE = [
  "Both parts are running.",
  "",
  "### Status",
  "",
  "| Part | State | Files | Checks | Notes |",
  "|---|---|---|---|---|",
  "| Theme tokens | nearly done | src/theme/tokens-dark.css, src/theme/tokens-light.css | 12 of 12 passed | waits for the switch |",
  "| Settings switch | waits for Allow | src/settings/AppearanceSwitch.svelte | not run yet | needs pnpm test |",
  "",
  "```",
  "pnpm --filter @notes/app exec vitest run src/settings/AppearanceSwitch.test.ts --reporter=verbose",
  "```",
  "",
  "See /Users/someone/Projects/notes-app/src/settings/appearance/AppearanceSwitchWithSystemDefault.svelte.",
].join("\n");

function answer(method: string, params: { session?: string }): unknown {
  switch (method) {
    case "projects.list":
      return [{ id: "p1", name: "notes-app", root: "/x" }];
    case "power.get":
      return { mode: "while_agents_work", awake: true };
    case "agents.list":
      return [session("c1", "Add dark mode to settings", "working"), session("s2", "Update README badges", "idle")];
    case "orchestration.list":
      return [
        {
          id: "t1",
          project: "p1",
          coordinator: "c1",
          workers: [{ session: "w1", name: "Theme tokens" }],
          limits: {},
          spent_micro_usd: 0,
        },
      ];
    case "review.list":
      return [
        {
          id: "r2",
          session: "s2",
          project: "p1",
          state: "open",
          summary: "Badges point at the new CI.",
          git_changes: [],
          files: [{ path: "README.md", additions: 4, deletions: 2 }],
        },
      ];
    case "agents.capacity":
      return { working: 1, limit: 3, queued: 0, research: 0 };
    case "board.list":
      return { entries: [] };
    case "permissions.pending":
      return [
        {
          id: "a1",
          session: "c1",
          project: "p1",
          tool: "Bash",
          input: { command: "pnpm test settings" },
          call: { kind: "execute", command: "pnpm test settings" },
          title: null,
        },
      ];
    case "agents.transcript":
      return {
        seq: 2,
        messages: [
          { kind: "user_text", text: "Add dark mode to the settings page", from: { kind: "person" } },
          { kind: "assistant_text", text: params.session === "c1" ? WIDE : "Done." },
        ],
      };
    case "coordinator.history":
      return {
        entries: [
          { id: 1, at_ms: now - 60_000, kind: "you", text: "What is left?" },
          { id: 2, at_ms: now - 50_000, kind: "reply", reply_to: 1, text: WIDE },
        ],
        unread: 0,
      };
    default:
      return null;
  }
}

/** Pairs the page with a computer that answers from `answer`. */
async function paired(page: Page): Promise<void> {
  await page.route("**/api/pair", (route) => route.fulfill({ json: { device: "d1", name: "Phone" } }));
  await page.routeWebSocket(/\/ws$/, (ws) => {
    let open = false;
    ws.send(JSON.stringify({ challenge: "c1" }));
    ws.onMessage((message) => {
      const frame = JSON.parse(String(message)) as { id: number; method: string; params?: { session?: string } };
      if (!open) {
        open = true;
        ws.send(JSON.stringify({ paired: "Phone" }));
        return;
      }
      ws.send(JSON.stringify({ id: frame.id, result: { data: answer(frame.method, frame.params ?? {}) } }));
    });
  });
  const url = new URL(process.env.OVRA_URL ?? "");
  await page.goto(`http://${url.host}/mobile.html#pair=AbCdEfGhIjKlMnOpQrStUv`);
  await page.getByRole("textbox", { name: "Name of this phone" }).fill("Phone");
  await page.getByRole("button", { name: "Pair" }).tap();
  await expect(page.getByRole("heading", { name: "Needs you" })).toBeVisible();
}

type Layout = { wide: string[]; endRoom: number; titleGaps: number[]; titleInsets: number[] };

/** Measures the open screen with its body scrolled to the end. */
function measure(): Layout {
  const body = document.querySelector<HTMLElement>("[data-testid=screen-body]");
  if (!body) throw new Error("no screen body");
  const wide: string[] = [];
  for (const el of [document.documentElement, document.body, body])
    if (el.scrollWidth > el.clientWidth)
      wide.push(`${el.dataset.testid ?? el.localName} ${el.scrollWidth} > ${el.clientWidth}`);
  // Anything drawn past the screen's right edge, though a box around it clips it.
  for (const el of body.querySelectorAll<HTMLElement>("*")) {
    if (el.closest(".md-table, pre")) continue;
    const r = el.getBoundingClientRect();
    if (r.width > 0 && r.right > innerWidth + 0.5)
      wide.push(`${el.localName}.${el.className} right ${Math.round(r.right)}`);
  }
  body.scrollTop = body.scrollHeight;
  const inner = body.firstElementChild as HTMLElement;
  const last = inner.lastElementChild;
  if (!last) throw new Error(`${location.hash}: empty screen`);
  const endRoom = body.getBoundingClientRect().bottom - last.getBoundingClientRect().bottom;
  const titleGaps: number[] = [];
  const titleInsets: number[] = [];
  for (const title of body.querySelectorAll<HTMLElement>(".group-title")) {
    const next = title.nextElementSibling as HTMLElement;
    const t = title.getBoundingClientRect();
    const n = next.getBoundingClientRect();
    titleGaps.push(Math.round(n.top - t.bottom));
    // The title's words start where the card's rows do.
    titleInsets.push(Math.round(t.left + parseFloat(getComputedStyle(title).paddingLeft) - n.left));
  }
  return { wide, endRoom, titleGaps, titleInsets };
}

test("phone screens fit the screen, keep clear of the bars and space groups alike", async ({ page }) => {
  await paired(page);
  // Each screen is measured once what it loads is on it.
  const screens: [string, (page: Page) => Locator][] = [
    ["#/", (p) => p.getByRole("button", { name: "Allow" })],
    ["#/tasks", (p) => p.getByRole("link", { name: /Add dark mode to settings/ })],
    ["#/coordinator", (p) => p.locator(".md-table")],
    ["#/computer", (p) => p.getByTestId("capacity")],
    ["#/task/c1", (p) => p.locator(".md-table")],
    ["#/task/s2", (p) => p.getByRole("heading", { name: "What it did" })],
  ];
  for (const [hash, ready] of screens) {
    await page.evaluate((h) => {
      location.hash = h;
    }, hash);
    await expect(ready(page).first()).toBeVisible();
    const layout = await page.evaluate(measure);
    expect(layout.wide, hash).toEqual([]);
    expect(layout.endRoom, hash).toBeGreaterThanOrEqual(16);
    for (const gap of layout.titleGaps) expect(gap, hash).toBe(8);
    for (const inset of layout.titleInsets) expect(inset, hash).toBe(16);
    // The wide table scrolls inside its own box.
    if (hash === "#/task/c1" || hash === "#/coordinator")
      expect(await page.locator(".md-table").evaluate((el) => el.scrollWidth > el.clientWidth)).toBe(true);
  }
});
