// Takes the screenshots on the site's landing page and in the README from the
// real UI in headless mode, with Ovra's own repository open and the fake agent:
//
//   just site-screenshots
//
// Writes site/public/screenshots/{coordinator,task,review,code}.png.

import { execFileSync } from "node:child_process";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import type { Session } from "../tests/e2e/ux/run.ts";

type Page = Session["page"];

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const OUT = join(REPO, "site/public/screenshots");

/** A clean copy of the repository at a short path, so the screenshots show committed files only. */
function cloneRepo(): string {
  const dir = join(mkdtempSync(join(tmpdir(), "ovra-site-")), "ovra");
  execFileSync("git", ["clone", "-q", "--depth", "8", "--single-branch", `file://${REPO}`, dir]);
  execFileSync("git", ["branch", "-m", "main"], { cwd: dir });
  execFileSync("git", ["remote", "remove", "origin"], { cwd: dir });
  return dir;
}

/** One request to the core over its WebSocket; returns the result's data. */
async function core(url: string, method: string, params: unknown): Promise<unknown> {
  const { host, searchParams } = new URL(url);
  const ws = new WebSocket(`ws://${host}/ws?token=${encodeURIComponent(searchParams.get("token") ?? "")}`);
  return new Promise((ok, fail) => {
    ws.onopen = () => ws.send(JSON.stringify({ id: 1, method, params }));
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

async function settle(page: Page): Promise<void> {
  await page.evaluate(() => document.fonts.ready);
  await page.mouse.move(0, 0);
  await page.waitForTimeout(300);
}

/** Presses an approval button once it can be pressed (requests arm a moment after they appear). */
async function press(button: ReturnType<Page["locator"]>): Promise<void> {
  await button.and(button.page().locator('[aria-disabled="false"]')).waitFor();
  await button.click();
}

export default async function screenshots(session: Session): Promise<void> {
  const root = cloneRepo();
  const { id } = (await core(session.url, "projects.add", { root })) as { id: string };
  // Requests show as cards, as they would for a project at Ask first.
  await core(session.url, "policy.set", { project: id, policy: { rules: [] } });
  const context = await session.browser.newContext({
    viewport: { width: 1440, height: 900 },
    deviceScaleFactor: 2,
    colorScheme: "dark",
  });
  await context.addInitScript((project) => localStorage.setItem("ovra.project", project), id);
  const page = await context.newPage();
  await page.goto(session.url);
  await page.getByRole("main", { name: "Coordinator" }).waitFor();
  const box = page.getByRole("textbox", { name: "Tell the Coordinator what to do" });
  const list = page.getByRole("navigation", { name: "Tasks" });
  const conversation = page.getByRole("log", { name: "Conversation with the Coordinator" });

  // A task in the person's own folder, with one agent and no copy.
  await page.getByRole("button", { name: /^How it runs/ }).click();
  await page.getByRole("menuitemradio", { name: /^In my folder/ }).click();
  await box.fill("Fix the typo in the README");
  await page.keyboard.press("ControlOrMeta+Enter");
  await list.getByRole("button", { name: /^Fix the typo in the README/ }).waitFor();
  await page.getByRole("button", { name: /^How it runs/ }).click();
  await page.getByRole("menuitemradio", { name: /^Coordinator/ }).click();
  // The Coordinator answers a quick question itself and splits a bigger task into parts.
  await box.fill("Which branch are we on?");
  await page.keyboard.press("ControlOrMeta+Enter");
  await conversation.getByTestId("coordinator-reply").first().waitFor();
  await box.fill("Write the release notes for the access levels");
  await page.keyboard.press("ControlOrMeta+Enter");
  await conversation.getByTestId("coordinator-task").first().waitFor();

  await list.getByRole("button", { name: /^Write the release notes/ }).waitFor();
  await settle(page);
  await page.screenshot({ path: join(OUT, "coordinator.png") });

  // The solo task asks before it runs a command.
  await list.getByRole("button", { name: /^Fix the typo in the README/ }).click();
  const dock = page.getByTestId("centre-dock");
  const run = dock.getByRole("group", { name: "Approval: Wants to run a command" });
  // Requests arm a moment after they appear; wait so the buttons look enabled.
  await run
    .getByRole("button", { name: /^Allow once/ })
    .and(page.locator('[aria-disabled="false"]'))
    .waitFor();
  await settle(page);
  await page.screenshot({ path: join(OUT, "task.png") });

  // The split task: answer its parts' requests, then review a part beside the task.
  await list.getByRole("button", { name: /^Write the release notes/ }).click();
  const asks = dock.getByTestId("task-parts-ask");
  const side = page.getByTestId("side");
  for (let i = 0; i < 3; i++) {
    const allow = asks
      .getByRole("button", { name: "Allow once" })
      .or(dock.getByRole("button", { name: /^Allow once/ }))
      .first();
    await allow.waitFor();
    await press(allow);
    await page.waitForTimeout(700);
  }
  const task = page.getByRole("main", { name: "Task" });
  await task.getByTestId("review-keep").or(task.getByTestId("review-show-changes")).first().waitFor();
  const show = task.getByTestId("review-show-changes");
  if (await show.isVisible()) await show.click();
  await side.waitFor();
  await settle(page);
  await page.screenshot({ path: join(OUT, "review.png") });

  // The project's own files and editor, in the side at full width.
  await list.getByRole("button", { name: /^Coordinator/ }).click();
  await page.getByRole("main", { name: "Coordinator" }).getByRole("button", { name: "Files" }).click();
  try {
    await side.getByRole("button", { name: "Expand the side" }).click();
    const full = page.getByTestId("side-over");
    const tree = full.getByRole("tree", { name: "Files" });
    await tree.waitFor();
    for (const name of ["crates", "core", "src"]) {
      await tree
        .getByRole("treeitem", { name: new RegExp(`^${name}\\b`) })
        .last()
        .click();
    }
    await page.keyboard.press("Alt+P");
    await page.getByRole("combobox").fill("crates/core/src/path.rs");
    await page.getByRole("option", { name: "crates/core/src/path.rs" }).click();
    await full.locator(".tok-keyword").first().waitFor();
  } catch (err) {
    await page.screenshot({ path: join(OUT, "../../../target/code-failed.png") });
    throw err;
  }
  await settle(page);
  await page.screenshot({ path: join(OUT, "code.png") });
  await context.close();
}
