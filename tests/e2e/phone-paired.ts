// The phone app paired with a computer that answers from canned data (no
// daemon state, so it runs beside anything else). Shared by
// specs/phone-layout.spec.ts and the clearance sweep (ux/clearance.ts).

import type { Page } from "@playwright/test";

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
export async function pairedPhone(page: Page, base = process.env.OVRA_URL ?? ""): Promise<void> {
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
  const url = new URL(base);
  await page.goto(`http://${url.host}/mobile.html#pair=AbCdEfGhIjKlMnOpQrStUv`);
  await page.getByRole("textbox", { name: "Name of this phone" }).fill("Phone");
  await page.getByRole("button", { name: "Pair" }).tap();
  await page.getByRole("heading", { name: "Needs you" }).waitFor();
}
