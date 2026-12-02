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
import { call, type Finding, measure, type Page, report, title, until } from "./harsh-kit.ts";
import type { Session } from "./run.ts";

/** The board's islands: what nothing may spill out of. */
const ISLANDS = "header.bar, .board > section[data-column], .sheet-place:not([hidden]) > *, [role=dialog], .popover";

const SIZES = [
  { width: 1100, height: 700 },
  { width: 1280, height: 720 },
  { width: 1440, height: 900 },
] as const;

type Pending = { id: string; session: string; cwd?: string; tool: string };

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
        for (const f of await measure(page, ISLANDS)) found.push({ screen: `${tag}-${label}`, ...f });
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

  report(session, out, found);
}
