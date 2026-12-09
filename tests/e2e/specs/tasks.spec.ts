import { execFileSync } from "node:child_process";
import { cpSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { coveredWords } from "../covered";
import { crampedPills } from "../insets";
import { expectOneScroll, expectScrollEnds, gapAboveDock, gapUnderHead } from "../scroll";
import { expectSelectsAll } from "../select";
import { clickWhenArmed, expect, expectAccessible, loadProject, openSide, pastResult, stopAgents, test } from "../test";

// Tasks in the new window (docs/specs/redesign-list.md): started from the
// Coordinator's box, waiting in the list's Needs you group, answered in the
// task's dock. The daemon runs with --fake-agent: a session asks to run
// `ls -la` and to edit README.md, then waits; each reply asks to run `git
// status`. A Coordinator task starts three parts (docs, tests, lint), and each
// asks to write NOTES.md in its copy, then waits for review.
// Approvals are shared by a daemon's projects, so these tests take turns, and
// each stops its agents when it ends.test.describe.configure({ mode: "serial" });
test.afterEach(({ page }) => stopAgents(page));

/** A repository with README.md committed, made once per worker and copied for each test. */
let template: string | undefined;
function gitTemplate(): string {
  if (template) return template;
  const dir = mkdtempSync(join(tmpdir(), "ovra-tasks-template-"));
  writeFileSync(join(dir, "README.md"), "teh readme\n");
  const git = (...args: string[]) => execFileSync("git", args, { cwd: dir });
  git("init", "-q", "-b", "main");
  git("config", "user.name", "e2e");
  git("config", "user.email", "e2e@example.invalid");
  git("add", ".");
  git("commit", "-q", "-m", "start");
  template = dir;
  return dir;
}

/** Opens a project with README.md (a git repository with `git`) on the Coordinator page; returns its folder. */
async function openProject(page: Page, prefix: string, { git = false } = {}): Promise<string> {
  const dir = mkdtempSync(join(tmpdir(), prefix));
  if (git) cpSync(gitTemplate(), dir, { recursive: true });
  else writeFileSync(join(dir, "README.md"), "teh readme\n");
  await page.clock.install();
  await loadProject(page, dir);
  await expect(page.getByRole("main", { name: "Coordinator" })).toBeVisible();
  return dir;
}

/** The Coordinator's box. */
function box(page: Page): Locator {
  return page.getByRole("textbox", { name: "Tell the Coordinator what to do" });
}

/** Picks how the next task runs from the box's chip, and turns on the box's other chips named in `more`. */
async function options(page: Page, how: string, ...more: string[]): Promise<void> {
  await page.getByRole("button", { name: /^How it runs/ }).click();
  await page.getByRole("menuitemradio", { name: new RegExp(`^${how}`) }).click();
  for (const name of more) await page.getByRole("button", { name, pressed: false }).click();
}

/** A task in the person's folder: one agent, no copy, no Coordinator. */
async function startInFolder(page: Page, text: string, ...more: string[]): Promise<void> {
  await options(page, "In my folder", ...more);
  await box(page).fill(text);
  await page.keyboard.press("ControlOrMeta+Enter");
  await page
    .getByRole("navigation", { name: "Tasks" })
    .getByRole("button", { name: new RegExp(`^${text}`) })
    .click();
  await expect(page.getByRole("main", { name: "Task" }).getByRole("heading", { name: text })).toBeVisible();
}

/** The approval box in the open task's dock asking `head` (Wants to run a command, Wants to change a file). */
function approval(page: Page, head: string): Locator {
  return page.getByTestId("centre-dock").getByRole("group", { name: `Approval: ${head}` });
}

test("a task in your folder is answered from the keyboard, and its steps fold once the turn ends", async ({ page }) => {
  const dir = await openProject(page, "ovra-tasks-keys-");
  // A click on the Coordinator's words gives its conversation the focus, so select all takes the conversation.
  const talk = page.getByRole("log", { name: "Conversation with the Coordinator" });
  await talk.getByText("Ask a question or give me a task.").click();
  await expect(talk).toBeFocused();
  await expectSelectsAll(page, talk, { steps: false });
  await startInFolder(page, "Fix the typo");
  const task = page.getByRole("main", { name: "Task" });
  const run = approval(page, "Wants to run a command");
  await expect(run.locator("pre")).toHaveText("ls -la");
  await expect(run).toContainText("The agent says: List files");
  // The task header says what waits, in the same words as its row.
  await expect(task).toContainText("Wants approval");
  const row = page.getByRole("navigation", { name: "Tasks" }).getByRole("button", { name: /^Fix the typo/ });
  await expect(row).toContainText("Wants approval");
  await expect(row).toHaveAttribute("aria-current", "page");
  await expectAccessible(page, "with a request waiting", "[data-testid=centre]");

  // The open task's request takes Mod+Enter from the rest of the page too (here its row in the list), not
  // only while the box has the focus.
  await row.focus();
  await page.clock.fastForward(600);
  await page.keyboard.press("ControlOrMeta+Enter");
  await pastResult(page, run);
  // The next request comes into the same place; Deny and explain sends a message with the Deny.
  const edit = approval(page, "Wants to change a file");
  await expect(edit).toContainText("README.md");
  await clickWhenArmed(page, edit.getByRole("button", { name: "Deny and explain…" }));
  const why = edit.getByRole("textbox", { name: "Why not: sent to the agent with the Deny" });
  await expect(why).toBeFocused();
  await page.keyboard.insertText("Leave the readme alone");
  await page.keyboard.press("Enter");

  await expect(task.getByText("Claude: Done.")).toBeVisible();
  expect(readFileSync(join(dir, "README.md"), "utf8")).toBe("teh readme\n");
  const transcript = task.getByTestId("transcript");
  // Once the turn is over, its steps fold into one line; opened, a command is a card: verb, mono object, result inside.
  const burst = transcript.getByTestId("burst");
  await expect(burst).toHaveCount(1);
  await expect(burst).not.toHaveAttribute("open");
  await burst.locator("summary").first().click();
  const ran = burst.locator(".step summary", { hasText: "Ran ls -la" });
  await expect(ran).toBeVisible();
  await expect(ran.locator("code")).toHaveText("ls -la");
  await expect(burst.getByTestId("tool-detail").first()).toBeHidden();
  await ran.click();
  await expect(burst.getByTestId("tool-detail").first()).toBeVisible();
  await expectSelectsAll(page, transcript);
  // A click on a step's line inside a selection still folds it.
  await transcript.focus();
  await page.keyboard.press("ControlOrMeta+KeyA");
  await ran.click();
  await expect(burst.getByTestId("tool-detail").first()).toBeHidden();
  await expectAccessible(page, "with the transcript open", "[data-testid=centre]");
});

test("over code on the whole window, Needs you opens the tasks: a task's request is answered there and Esc leaves the code", async ({
  page,
}) => {
  await openProject(page, "ovra-tasks-over-code-");
  await startInFolder(page, "Fix the typo");
  const over = await openSide(page, { tab: "files", width: "full" });
  const needs = page.getByTestId("needs-button");
  // Its dots say how the tasks are: the one that waits first.
  await expect(needs.getByTestId("needs-dots").locator(".glyph").first()).toHaveAttribute("data-status", "needs-you");
  await needs.click();
  const panel = page.getByTestId("tasks-panel");
  await panel
    .getByRole("navigation", { name: "Tasks" })
    .getByRole("button", { name: /^Fix the typo/ })
    .click();
  const run = panel.getByTestId("centre-dock").getByRole("group", { name: "Approval: Wants to run a command" });
  await expect(run.locator("pre")).toHaveText("ls -la");
  await expectAccessible(page, "with the tasks over the code", "[data-testid=tasks-panel]");
  await page.clock.fastForward(600);
  await clickWhenArmed(page, run.getByRole("button", { name: "Allow once" }));
  await pastResult(page, run);
  await panel.getByTestId("tasks-panel-back").click();
  await expect(panel.getByRole("navigation", { name: "Tasks" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(panel).toBeHidden();
  await expect(over).toBeVisible();
});

test("a Coordinator task's parts wait in Needs you, and Next walks the person through their requests", async ({
  page,
}) => {
  await openProject(page, "ovra-tasks-parts-", { git: true });
  // A quick question gets the Coordinator's own answer, no task (the fake answers questions this way).
  await box(page).fill("Which branch are we on?");
  await page.keyboard.press("ControlOrMeta+Enter");
  const conversation = page.getByRole("log", { name: "Conversation with the Coordinator" });
  await expect(conversation.getByTestId("coordinator-reply")).toHaveText(/Answer: Which branch are we on\?/);
  await box(page).fill("Write the notes");
  await page.keyboard.press("ControlOrMeta+Enter");
  // The conversation says it started, and the person stays in the (empty) box for the next one.
  await expect(conversation.getByTestId("coordinator-task").first()).toContainText("Write the notes");
  await expect(box(page)).toBeFocused();
  await expect(box(page)).toHaveValue("");

  // Its parts ask one by one; the top bar counts the tasks that wait, and so does the title: one task, its
  // three parts asking (ADR 0022, amended). The task's row says the most urgent of them, and the parts that wait
  // hang under it as a branch (owner, 2026-12-08), not as task rows.
  const list = page.getByRole("navigation", { name: "Tasks" });
  await expect(page.getByTestId("top-bar").getByRole("button", { name: /^Needs you/ })).toHaveText(/1/);
  await expect(page).toHaveTitle("(1) Ovra");
  await expect(list.getByRole("button", { name: /^Write the notes/ })).toContainText("Wants approval");
  await expect(list.getByTestId("agent-row")).toHaveCount(3);

  // Next (Alt+J in a browser tab) opens the first part that waits beside its task, on the side's Parts tab,
  // its request focused.
  const task = page.getByRole("main", { name: "Task" });
  const side = page.getByTestId("side");
  const write = side.getByRole("group", { name: "Approval: Wants to change a file" });
  await page.keyboard.press("Alt+J");
  await expect(write).toBeFocused();
  await expect(write).toContainText("NOTES.md");
  await expect(page.getByTestId("side-tab-parts")).toHaveAttribute("aria-selected", "true");
  // The task's dock and the part's end on one line, whatever stands above them.
  const bottom = async (dock: Locator) => {
    const b = await dock.getByTestId("task-footer").boundingBox();
    return b ? Math.round(b.y + b.height) : null;
  };
  expect(await bottom(side.getByTestId("part-chat"))).toBe(await bottom(page.getByTestId("centre-dock")));
  // On the Coordinator the side shows another tab, though it remembers Parts and that agent: its row opens it again.
  const beside = await list.locator("[data-testid=agent-row].beside").getAttribute("data-row");
  // Its menu says where agents open, the choice marked (owner, 2026-12-09).
  await list.locator(`[data-row="${beside}"]`).click({ button: "right" });
  await expect(page.getByRole("menuitemradio", { name: "Open beside" })).toHaveAttribute("aria-checked", "true");
  await expect(page.getByRole("menuitemradio", { name: "Open in the middle" })).toHaveAttribute(
    "aria-checked",
    "false",
  );
  await page.keyboard.press("Escape");
  await list.getByRole("button", { name: /^Coordinator/ }).click();
  await expect(page.getByRole("main", { name: "Coordinator" })).toBeVisible();
  await list.locator(`[data-row="${beside}"]`).click();
  await expect(write).toBeVisible();
  await expect(task).toBeVisible();
  await clickWhenArmed(page, write.getByRole("button", { name: /^Allow once/ }));
  // Several parts' requests: each is a row in the task's dock, answered there; Details opens its full card.
  const asks = page.getByTestId("centre-dock").getByTestId("task-parts-ask");
  await expect(asks.getByTestId("parts-ask-row")).toHaveCount(2);
  await clickWhenArmed(page, asks.getByTestId("parts-ask-row").first().getByRole("button", { name: "Allow once" }));
  await expect(asks.getByTestId("parts-ask-row")).toHaveCount(1);
  await clickWhenArmed(page, asks.getByRole("button", { name: "Allow once" }));
  await expect(asks).toHaveCount(0);
  await page.clock.fastForward(600);
  // Then the task's field comes back, under the conversation that ends with the work to look at once it is ready.
  await expect(task.getByTestId("task-composer")).toBeVisible();
  // A part then waits for review: its own conversation on Agents ends with "Ready to look at".
  const pick = side.getByTestId("part-pick");
  const item = (name: string) => page.getByRole("menuitemradio", { name: new RegExp(`^${name}\\b`) });
  await pick.click();
  await item("lint").click();
  await expect(side.getByTestId("part-chat").getByTestId("ready-look")).toBeVisible();
  // Each part now waits for review instead, in words in the header's menu; the title counts their task once.
  await expect(page).toHaveTitle("(1) Ovra");
  await pick.click();
  for (const part of ["docs", "tests", "lint"]) await expect(item(part)).toContainText("Ready for review");
  await page.keyboard.press("Escape");
});

test("a working agent's text streams under a live line; a reply waits for its step and a side question does not", async ({
  page,
}) => {
  await openProject(page, "ovra-tasks-stream-");
  // The fake agent stays mid-sentence for prompts that start with "Stream".
  await startInFolder(page, "Stream the notes");
  const task = page.getByRole("main", { name: "Task" });
  const transcript = task.getByTestId("transcript");
  await expect(transcript.getByTestId("streaming-text")).toHaveText(
    /Reading the code first, then I will run the tests/,
  );
  // The line above the box says what it does now and for how long.
  const live = task.getByTestId("task-live");
  await expect(live).toBeVisible();
  await page.clock.fastForward(3000);
  await expect(live).toContainText("· 3s");

  // A reply while it works waits for the step to end; a side question is answered beside the turn.
  const reply = task.getByRole("textbox", { name: "Message to Claude" });
  await reply.fill("Also look at the docs");
  await task.getByRole("button", { name: "Send after this step" }).click();
  await expect(task.getByTestId("queued-message")).toHaveText(/Also look at the docs/);
  await reply.fill("/btw what comes next?");
  await task.getByRole("button", { name: "Ask now" }).click();
  await expect(task.getByTestId("side-answer")).toContainText("Aside: what comes next?");
  await expect(transcript.getByTestId("streaming-text")).toBeVisible();

  // In a narrow window Stop keeps its word and the title is never cut: what shows the state goes on a row under it.
  const wide = page.viewportSize();
  await page.setViewportSize({ width: 900, height: 600 });
  const stop = task.getByTestId("task-stop");
  const title = task.getByRole("heading", { level: 2 });
  await expect(stop).toHaveText("Stop");
  await expect(task.getByTestId("centre-meta").getByTestId("task-state")).toContainText("Working");
  expect(await title.evaluate((h) => h.scrollWidth <= h.clientWidth)).toBe(true);
  if (wide) await page.setViewportSize(wide);

  // Stop ends the step, and the queued reply goes.
  await stop.click();
  await expect(task.getByTestId("queued-message")).toHaveCount(0);
  await expect(transcript.getByText("Also look at the docs")).toBeVisible();
  await expect(transcript.getByTestId("streaming-text")).toHaveCount(0);
});

// The owner's scroll broke while an agent wrote: each bit of text pulled the view back down under
// their trackpad. A move up stops following at once; back at the end, it follows again.
test("scrolling up while text streams in stays where the person put it, and follows again at the end", {
  tag: "@extra",
}, async ({ page }) => {
  await openProject(page, "ovra-tasks-follow-");
  // The fake agent writes a new line every 100 ms for prompts that start with "Follow".
  await startInFolder(page, "Follow the stream");
  const log = page.getByRole("main", { name: "Task" }).getByTestId("transcript");
  const measure = () =>
    log.evaluate((b) => ({ gap: b.scrollHeight - b.scrollTop - b.clientHeight, height: b.scrollHeight }));
  await expect
    .poll(async () => (await measure()).height - (await log.evaluate((b) => b.clientHeight)))
    .toBeGreaterThan(400);
  await expect.poll(async () => (await measure()).gap).toBeLessThanOrEqual(2);

  // A few pixels up, as a trackpad moves: what comes in next leaves the view where it is.
  await log.hover();
  await page.mouse.wheel(0, -30);
  await expect(page.getByTestId("jump-to-latest")).toBeVisible();
  const before = await measure();
  await expect.poll(async () => (await measure()).height).toBeGreaterThan(before.height + 200);
  expect((await measure()).gap).toBeGreaterThan(200);

  // Back down to the end: it follows again.
  await page.mouse.wheel(0, 100000);
  await expect(page.getByTestId("jump-to-latest")).toBeHidden();
  const back = await measure();
  await expect.poll(async () => (await measure()).height).not.toBe(back.height);
  await expect.poll(async () => (await measure()).gap).toBeLessThanOrEqual(2);
});

test("a conversation keeps its end in view through folds, answers that replace their streamed text and lines that grow, unless the person scrolled up, and opens at its New line", {
  tag: "@extra",
}, async ({ page }) => {
  await openProject(page, "ovra-tasks-reflow-");
  // The fake agent reads twice, then streams two answers, for prompts that start with "Reflow".
  await startInFolder(page, "Reflow the answer");
  const task = page.getByRole("main", { name: "Task" });
  const log = task.getByTestId("transcript");
  const jump = page.getByTestId("jump-to-latest");
  const gap = () => log.evaluate((b) => b.scrollHeight - b.scrollTop - b.clientHeight);
  for (const file of ["README.md", "NOTES.md"])
    await clickWhenArmed(
      page,
      approval(page, "Wants to read a file")
        .filter({ hasText: file })
        .getByRole("button", { name: /^Allow once/ }),
      { goOn: true },
    );
  // The steps fold as the answer comes, and each answer replaces its streamed text: the end stays.
  await expect(log.getByTestId("burst").locator("details[open]")).toHaveCount(0);
  await expect(task.getByTestId("task-state")).not.toHaveAttribute("title", /^Working/);
  await expect.poll(gap).toBeLessThanOrEqual(2);
  await expect(jump).toBeHidden();

  // As WebKit lays it out (it keeps no scroll anchor): the log shrinks under the end, then grows
  // again before the scroll event.
  const reflow = () =>
    log.evaluate((b) => {
      b.style.overflowAnchor = "none";
      const lines = [...b.querySelectorAll<HTMLElement>(".entries > li")].slice(-4);
      for (const line of lines) line.style.display = "none";
      void b.scrollTop;
      for (const line of lines) line.style.display = "";
    });
  await reflow();
  await expect.poll(gap).toBeLessThanOrEqual(2);
  await expect(jump).toBeHidden();
  // A line grows with no new message (a picture loading): the end stays in view.
  const grow = () =>
    log.evaluate((b) => {
      const room = document.createElement("div");
      room.style.height = "300px";
      const lines = [...b.querySelectorAll<HTMLElement>(".entries > li")].filter((line) => line.offsetHeight > 0);
      lines.at(-1)?.append(room);
    });
  await grow();
  await expect.poll(gap).toBeLessThanOrEqual(2);
  await expect(jump).toBeHidden();

  // Scrolled up a little: a line that grows leaves the place the person reads.
  await log.hover();
  await page.mouse.wheel(0, -30);
  await expect(jump).toBeVisible();
  const top = await log.evaluate((b) => b.scrollTop);
  await grow();
  expect(await gap()).toBeGreaterThan(300);
  expect(await log.evaluate((b) => b.scrollTop)).toBe(top);

  // Away in the Coordinator while the answer to a reply comes, then back: the task opens at its New
  // line, near the top, with what came after it under it.
  await task.getByRole("textbox", { name: "Message to Claude" }).fill("More");
  await task.getByRole("button", { name: "Send", exact: true }).click();
  const tasks = page.getByRole("navigation", { name: "Tasks" });
  await tasks.getByRole("button", { name: /^Coordinator/ }).click();
  const row = tasks.getByRole("button", { name: /^Reflow the answer/ });
  await expect(row).toContainText("1 new reply", { timeout: 5000 });
  await row.click();
  const line = log.getByTestId("new-divider");
  await expect(line).toBeVisible();
  const at = await line.evaluate((l) => {
    const scroller = l.closest("[data-testid=transcript]");
    if (!scroller) throw new Error("no transcript");
    return l.getBoundingClientRect().top - scroller.getBoundingClientRect().top;
  });
  expect(at).toBeGreaterThanOrEqual(0);
  expect(at).toBeLessThan(40);
  await expect(jump).toBeVisible();
});

test("a command the agent left in the background shows above the box until the person stops it", async ({ page }) => {
  await openProject(page, "ovra-tasks-background-");
  // The fake agent ends its turn with the tests running in the background for prompts that start with "Background".
  await startInFolder(page, "Background test run");
  const task = page.getByRole("main", { name: "Task" });
  const job = task.getByTestId("task-background");
  await expect(job).toContainText("Run both test targets");
  await expect(task.getByTestId("task-state")).toHaveAttribute("title", /^Working/);

  await job.getByRole("button", { name: "Run both test targets" }).click();
  await expect(task.getByTestId("task-background-output")).toHaveText("output of Run both test targets");
  await job.getByRole("button", { name: "Stop" }).click();
  await expect(job).toHaveCount(0);
  await expect(task.getByTestId("task-state")).not.toHaveAttribute("title", /^Working/);
});

test("reply to an agent, allow with the mouse, read who decided in the activity log, stop it while it waits and archive it", async ({
  page,
}) => {
  await openProject(page, "ovra-tasks-reply-");
  await startInFolder(page, "Tidy up");
  const task = page.getByRole("main", { name: "Task" });
  for (const head of ["Wants to run a command", "Wants to change a file"])
    await clickWhenArmed(page, approval(page, head).getByRole("button", { name: /^Allow once/ }), { goOn: true });
  await expect(task.getByText("Claude: Done.")).toBeVisible();

  // With the side closed, the file it changed opens over the conversation: Space closes it, Open beside
  // moves it into the side (viewers/peek.svelte.ts).
  const burst = task.getByTestId("transcript").getByTestId("burst");
  await burst.locator("summary").first().click();
  await burst.locator(".step summary", { hasText: "README.md" }).click();
  const open = burst.getByRole("button", { name: "Open README.md" });
  await open.click();
  const look = page.getByRole("dialog", { name: "README.md" });
  await expect(look.getByTestId("markdown-view")).toContainText("readme");
  await expect(page.getByTestId("side")).toBeHidden();
  await expectAccessible(page, "with a file over the conversation", "[data-testid=quick-look]");
  await page.keyboard.press("Space");
  await expect(look).toBeHidden();
  await expect(open).toBeFocused();
  await open.click();
  // Copy stays in sight, the rest under More, which opens inside the look and closes alone by Escape.
  await expect(look.getByRole("button", { name: "Copy" })).toBeVisible();
  await look.getByRole("button", { name: "More" }).click();
  await expect(look.getByRole("menuitem", { name: "Copy relative path" })).toBeVisible();
  await expectAccessible(page, "with the look's More menu", "[data-testid=quick-look]");
  await page.keyboard.press("Escape");
  await expect(look.getByRole("menu")).toBeHidden();
  await expect(look).toBeVisible();
  await look.getByRole("button", { name: "Open beside" }).click();
  await expect(look).toBeHidden();
  await expect(page.getByTestId("side")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("side")).toBeHidden();

  const reply = task.getByRole("textbox", { name: "Message to Claude" });
  await reply.fill("Check the status too");
  await task.getByRole("button", { name: "Send", exact: true }).click();
  const status = approval(page, "Wants to run a command");
  await expect(status.locator("pre")).toHaveText("git status");
  // The request in the dock leaves the log little room: it scrolls alone, with no blank under it, and
  // its text runs right up to the request, in a short window as in a tall one.
  await page.setViewportSize({ width: 1024, height: 520 });
  await expectOneScroll(page);
  expect(await gapAboveDock(page), "blank between the log and the request, 1024x520").toBeLessThanOrEqual(2);
  // ...and up to the header's line, never cut off at a strip of blank under it (owner, 2026-12-09).
  expect(await gapUnderHead(page), "blank under the header, 1024x520").toBe(0);
  // Yet scrolled to its end, the log (and whatever else scrolls) shows a clear gap after its last line (owner, 2026-12-08).
  await expectScrollEnds(page, "a task waiting on a command, 1024x520");
  await page.setViewportSize({ width: 1600, height: 1000 });
  expect(await gapAboveDock(page), "blank between the log and the request, 1600x1000").toBeLessThanOrEqual(2);
  await page.setViewportSize({ width: 1280, height: 720 });
  const row = page.getByRole("navigation", { name: "Tasks" }).getByRole("button", { name: /^Tidy up/ });
  await expect(row).toContainText("Wants approval");

  // The task's activity, then the project's log: what was decided and by whom, newest first.
  await task.getByRole("button", { name: "Activity" }).click();
  const side = page.getByTestId("side");
  await expect(page.getByTestId("side-tab-activity")).toHaveAttribute("aria-selected", "true");
  await side.getByRole("button", { name: "Open the activity log" }).click();
  const entries = side.getByTestId("audit-entry");
  await expect(entries.first()).toBeVisible();
  // Each row is one line; opened, it says who allowed it.
  for (const row of await entries.locator(".row").all()) await row.click();
  // A start without a sandbox comes first, under Worth a look.
  await expect(side.getByTestId("audit-look")).toContainText("Agent started without a sandbox");
  await expect(side.getByTestId("audit-group").first()).toContainText("Allowed by a person");
  await expect(side.getByTestId("side-body")).toContainText("SHA-256 of what it writes");
  await expect(side.getByTestId("side-body")).toContainText("no sandbox");

  // Stop ends the step it waits in: its request goes, and the task waits for the person.
  await task.getByTestId("task-stop").click();
  await expect(status).toHaveCount(0);
  await expect(row).not.toContainText("Wants approval");
  await expect(page).toHaveTitle("Ovra");
  // Archive asks nothing then: the window goes back to the Coordinator and the row leaves the list.
  await task.getByRole("button", { name: "More" }).click();
  await page.getByRole("menuitem", { name: "Archive" }).click();
  await expect(page.getByRole("main", { name: "Coordinator" })).toBeVisible();
  await expect(row).toHaveCount(0);
});

test("at 1024x700 the request's answers are in sight and nothing covers them", async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 700 });
  await openProject(page, "ovra-tasks-small-");
  await startInFolder(page, "Fix the typo");
  const run = approval(page, "Wants to run a command");
  await expect(run.locator("pre")).toHaveText("ls -la");
  await page.clock.fastForward(600);
  for (const name of [/^Deny$/, /^Allow once/, /^Deny and explain…$/, /^Always allow/]) {
    const button = run.getByRole("button", { name });
    await expect(button).toBeInViewport({ ratio: 1 });
    // Nothing is drawn over it: a click lands on the button.
    const box = await button.boundingBox();
    const hit = await page.evaluate(
      ([x, y]) => document.elementFromPoint(x ?? 0, y ?? 0)?.closest("button")?.textContent ?? "",
      [(box?.x ?? 0) + (box?.width ?? 0) / 2, (box?.y ?? 0) + (box?.height ?? 0) / 2],
    );
    expect(hit, `what a click on ${name} hits`).toMatch(name.source.replace(/[$^]/g, ""));
  }
  await expect(page).toHaveTitle("(1) Ovra");
});

test("plan first holds the agent's changes until the person approves its plan", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("ovra.agents.prefs", JSON.stringify({ planFirst: true })));
  const dir = await openProject(page, "ovra-tasks-plan-");
  // Turned on in Settings > Extras, it is offered for one agent's tasks.
  await startInFolder(page, "Plan the typo fix", "Plan first");
  const task = page.getByRole("main", { name: "Task" });
  // Even a command the fake agent's settings would allow comes to the person, and says why.
  const run = approval(page, "Wants to run a command");
  await expect(run.locator("pre")).toHaveText("ls -la");
  await expect(run).toContainText("Plan first: the agent wants to run this before you approved its plan.");
  // Its edit is refused without asking; the turn ends with the plan to approve.
  await clickWhenArmed(page, run.getByRole("button", { name: /^Allow once/ }), { goOn: true });
  const bar = task.getByTestId("plan-bar");
  await expect(bar.getByRole("button", { name: "Approve plan" })).toBeVisible();
  await expect(approval(page, "Wants to change a file")).toHaveCount(0);
  expect(readFileSync(join(dir, "README.md"), "utf8")).toBe("teh readme\n");

  await bar.getByRole("button", { name: "Approve plan" }).click();
  await expect(bar).toHaveCount(0);
  await expect(approval(page, "Wants to run a command").locator("pre")).toHaveText("git status");
});

test("a report's Ready to start items start by themselves; Undo offers them as a question", async ({ page }) => {
  await openProject(page, "ovra-tasks-items-", { git: true });
  await startInFolder(page, "Find bugs");
  const items = page.getByTestId("agent-items");
  const tasks = page.getByRole("navigation", { name: "Tasks" }).getByRole("button", { name: /^Item/ });
  await expect(items.getByTestId("agent-items-line")).toHaveText("Started items 1 and 2 as separate tasks.");
  await expect(tasks).toHaveCount(2);
  await items.getByRole("button", { name: "Undo" }).click();
  await expect(items.getByRole("heading", { name: "Start these as separate tasks?" })).toBeVisible();
  await expect(tasks).toHaveCount(0);
  // A question about the card reaches the agent with the items it shows.
  await items.getByRole("button", { name: "Ask about these" }).click();
  await expect(page.getByRole("textbox", { name: "Message to Claude" })).toHaveValue(/1\. Race in watch\.rs/);
  await items.getByRole("button", { name: "Start all" }).click();
  await expect(items.getByTestId("agent-items-line")).toContainText("Started items 1 and 2");
  // Finished ones fold into the block's "N done" row: count both.
  const done = page.getByRole("navigation", { name: "Tasks" }).getByRole("button", { name: /^\d+ done$/ });
  const listed = async () =>
    (await tasks.count()) + ((await done.count()) ? Number.parseInt((await done.textContent()) ?? "0", 10) : 0);
  await expect.poll(listed, { intervals: [25] }).toBe(2);
});

test("a file and an issue added with @ go with the task, and always allow adds a rule that the next request meets", async ({
  page,
}) => {
  await openProject(page, "ovra-tasks-context-");
  await options(page, "In my folder");
  // Tasks that start with "Sandboxed" run `npm test` twice in a fake sandbox with a limited network.
  const field = box(page);
  await field.fill("Sandboxed: run the tests for ");
  await field.press("End");
  await page.keyboard.insertText("@READ");
  const menu = page.getByTestId("context-menu");
  await expect(menu.getByRole("option", { name: /README\.md/ }).first()).toBeVisible();
  await page.keyboard.press("Enter");
  // The file goes into the sentence as a pill: its name after an em space, drawn under the field.
  await expect(field).toHaveValue("Sandboxed: run the tests for \u2003\u2060README.md ");
  await expect(page.getByTestId("context-pills").locator(".pill")).toHaveText(/README\.md/);
  // Its icon and name keep room inside the pill's ground.
  expect(await page.evaluate(crampedPills)).toEqual([]);
  // `@#` lists GitHub issues through the fake forge; the chosen one goes too.
  await page.keyboard.insertText("and @#login");
  await expect(menu.getByRole("option", { name: /#12/ })).toBeVisible();
  await page.keyboard.press("Enter");
  // An issue read when chosen stays a chip under the field.
  await expect(page.getByTestId("context-chip")).toHaveText([/#12/]);
  await page.keyboard.press("ControlOrMeta+Enter");
  await page
    .getByRole("navigation", { name: "Tasks" })
    .getByRole("button", { name: /^Sandboxed/ })
    .click();
  const task = page.getByRole("main", { name: "Task" });
  // The agent gets the file's name and the issue after the task; the conversation folds them.
  const sent = task.locator("details", { hasText: "Context sent" });
  await sent.locator("summary").click();
  await expect(sent).toContainText("File: `README.md`");
  await expect(sent).toContainText("GitHub issue #12");
  await expect(task.getByTestId("sent-pill")).toHaveText("README.md");
  expect(await page.evaluate(crampedPills)).toEqual([]);

  const run = approval(page, "Wants to run a command");
  await expect(run.locator("pre")).toHaveText("npm test");
  const always = run.getByTestId("approval-always");
  await expect(always).toHaveText(/^Always allow/);
  await clickWhenArmed(page, always);
  // The second `npm test` asks nobody: the turn ends with both runs.
  await expect(task.getByTestId("transcript").getByText("The tests ran twice.")).toBeVisible();
  await expect(approval(page, "Wants to run a command")).toHaveCount(0);

  // The rule shows in Settings > Rules, exact and marked, with Remove.
  await page.keyboard.press("ControlOrMeta+K");
  await page.keyboard.insertText(">rules");
  await page.getByRole("option", { name: /Rules/ }).click();
  const rule = page.getByTestId("policy-rule");
  await expect(rule).toHaveCount(1);
  await expect(rule).toContainText(/Bash\(npm test\)\s*exactly\s*Auto\s*From an approval/);
  await expect(rule.getByRole("button", { name: "Remove Bash(npm test) exactly auto" })).toBeVisible();
});

test("a reply to one item of an earlier answer quotes it, and the quote finds the item again", async ({ page }) => {
  await openProject(page, "ovra-tasks-reply-", { git: true });
  await startInFolder(page, "Find bugs");
  const task = page.getByRole("main", { name: "Task" });
  await expect(page.getByTestId("agent-items-line")).toContainText("Started items 1 and 2");
  // Ready to start opens by itself: reply to its first item from the arrow at the item's end.
  const item = task.getByTestId("agent-text").locator("li", { hasText: "Race in watch.rs" });
  await item.hover();
  await page.getByTestId("reply-item").click();
  const field = page.getByRole("textbox", { name: "Message to Claude" });
  await expect(field).toBeFocused();
  await expect(page.getByTestId("reply-quote")).toHaveText("Race in watch.rs");
  await field.fill("Is the race real?");
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("reply-quote")).toHaveCount(0);
  const sent = task.getByTestId("sent-quote");
  await expect(sent).toHaveText("Race in watch.rs");
  await expect(sent.locator("xpath=following-sibling::p")).toHaveText("Is the race real?");

  // Folded again, the quote opens the section and marks the item.
  await task.getByRole("button", { name: /^Ready to start/ }).click();
  await expect(item).toBeHidden();
  await sent.click();
  await expect(item).toBeVisible();
  await expect(item).toHaveClass(/quoted-flash/);
});

test("a press on the row of the task already open flashes its conversation over what it shows, then lets it be", async ({
  page,
}) => {
  await openProject(page, "ovra-tasks-flash-");
  await startInFolder(page, "Find bugs");
  const task = page.getByRole("main", { name: "Task" });
  await page
    .getByRole("navigation", { name: "Tasks" })
    .getByRole("button", { name: /^Find bugs/ })
    .click();
  const wash = task.locator(":scope > [data-flash]");
  await expect(wash).toHaveCount(1);
  // The wash lies over the conversation, whose own background once hid it.
  const over = await task.evaluate((main) => {
    const layer = main.querySelector<HTMLElement>(":scope > [data-flash]");
    if (!layer) return false;
    layer.style.pointerEvents = "auto";
    const r = main.getBoundingClientRect();
    const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2) === layer;
    layer.style.pointerEvents = "none";
    return hit;
  });
  expect(over).toBe(true);
  await expect(wash).toHaveCount(0, { timeout: 4000 });
});

test("the person edits their own message from its toolbar, and it shows the new words, edited", async ({ page }) => {
  await openProject(page, "ovra-tasks-edit-", { git: true });
  await startInFolder(page, "Find bugs");
  const task = page.getByRole("main", { name: "Task" });
  await expect(page.getByTestId("agent-items-line")).toContainText("Started items 1 and 2");
  const mine = task.locator("li.mine").first();
  await mine.hover();
  await mine.getByTestId("edit-message").click();
  const field = mine.getByTestId("edit-field");
  await expect(field).toBeFocused();
  await expect(field).toHaveValue("Find bugs");
  await field.fill("Find bugs in watch.rs only");
  await page.keyboard.press("Enter");
  await expect(mine).toContainText("Find bugs in watch.rs only");
  await expect(mine.getByTestId("sent-at")).toHaveAttribute("data-ago", /edited$/);
});

test("Reply buttons never cover words, in a task at any width and on the Coordinator page", { tag: "@look" }, async ({
  page,
}) => {
  await openProject(page, "ovra-tasks-gutter-", { git: true });
  const buttons = '[data-testid="reply-item"], [data-testid="message-bar"]';
  const conversation = page.getByRole("log", { name: "Conversation with the Coordinator" });
  const said = conversation.getByTestId("coordinator-reply");
  // A short answer: its toolbar sits over its corner, half in the room above it, over no words.
  await box(page).fill("Hi?");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(said).toHaveText(/Answer: Hi\?/);
  await said.hover({ position: { x: 4, y: 4 } });
  const bar = said.getByTestId("message-bar");
  await expect(bar).toBeVisible();
  // When it came, under it, in the room between lines.
  await expect(said.getByTestId("sent-at")).toHaveAttribute("data-ago", "now");
  await expect(said.getByTestId("sent-at")).toHaveCSS("opacity", "1");
  expect(await conversation.evaluate(coveredWords, { buttons })).toEqual([]);
  await expect(said).toHaveCSS("padding-top", "0px");
  // The person's line says when it was sent, beside it.
  const mine = conversation.locator("li.you").last();
  await mine.hover();
  await expect(mine.getByTestId("sent-at")).toBeVisible();
  // A long answer reaching the column's end: the bar may lie over its own first line's end, never over other lines.
  await box(page).fill(
    "Which branch are we on, and which of the others still wait for a review before the release at the end of the week?",
  );
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(said).toHaveCount(2);
  await said.last().hover({ position: { x: 4, y: 30 } });
  await expect(said.last().getByTestId("reply-message")).toBeVisible();
  expect(await conversation.evaluate(coveredWords, { buttons, own: true })).toEqual([]);

  await startInFolder(page, "Wide items");
  const task = page.getByRole("main", { name: "Task" });
  const items = task.getByTestId("agent-text").locator("li");
  await expect(items).toHaveCount(3);
  for (const width of [720, 1100, 1600]) {
    await page.setViewportSize({ width, height: 800 });
    for (const item of await items.all()) {
      // The pointer on the item's first words, as a person reaches for it.
      await item.hover({ position: { x: 4, y: 4 } });
      await expect(page.getByTestId("reply-item")).toBeVisible();
      expect(await task.evaluate(coveredWords, { buttons, own: true }), `at ${width} px`).toEqual([]);
    }
  }
  // The arrow stays while the pointer travels to it from the words.
  const first = items.first();
  await first.hover({ position: { x: 4, y: 4 } });
  const arrow = await page.getByTestId("reply-item").boundingBox();
  if (!arrow) throw new Error("no Reply arrow");
  // Through the list's gutter, between the words and the arrow, which is no item's.
  const y = arrow.y + arrow.height / 2;
  await page.mouse.move(arrow.x - 2, y);
  await page.mouse.move(arrow.x + arrow.width / 2, y);
  await page.getByTestId("reply-item").click();
  await expect(page.getByTestId("reply-quote")).toContainText("Give the agent a way");
});

test("an answer's time never lies over the task line hung under it", { tag: "@look" }, async ({ page }) => {
  // The person's line, as the Coordinator's answer: the task it starts then hangs under its words, as a real
  // answer that starts a task does (owner, 2026-12-09: "16m ago" lay over the task's title).
  const words = "Sort the board and take the links work";
  await page.routeWebSocket(/\/ws/, (ws) => {
    const server = ws.connectToServer();
    server.onMessage((message) =>
      ws.send(
        String(message).replaceAll(`"kind":"you","text":"${words}"`, `"kind":"reply","reply_to":0,"text":"${words}"`),
      ),
    );
  });
  await openProject(page, "ovra-tasks-time-under-");
  await box(page).fill(words);
  await page.keyboard.press("ControlOrMeta+Enter");
  const conversation = page.getByRole("log", { name: "Conversation with the Coordinator" });
  const said = conversation.getByTestId("coordinator-reply");
  await expect(said).toContainText(words);
  const hung = conversation.locator("li.line").getByTestId("coordinator-task");
  await expect(hung).toBeVisible();
  // "16m ago" is longer than "now", long enough to reach the task's title past its hook.
  await page.clock.fastForward("16:00");
  await expect(said.getByTestId("sent-at")).toHaveAttribute("data-ago", "16m ago");
  // The parts' approvals wait as cards under it, in the conversation: the person scrolls up to the answer.
  await conversation.hover();
  await page.mouse.wheel(0, -4000);
  await said.hover({ position: { x: 4, y: 4 } });
  await expect(said.getByTestId("sent-at")).toHaveCSS("opacity", "1");
  expect(await conversation.evaluate(coveredWords, { buttons: '[data-testid="sent-at"]' })).toEqual([]);
});

test("with the eye on, the agent gets the open file, its lines on screen and the selection, once", async ({ page }) => {
  const dir = await openProject(page, "ovra-tasks-sees-");
  writeFileSync(join(dir, "notes.txt"), "alpha\nbeta\ngamma\n");
  const side = await openSide(page, { tab: "files", width: "side" });
  await side.getByRole("treeitem", { name: /notes\.txt/ }).click();
  await side.locator('.text-line[data-line="2"]').dblclick();
  const eye = page.getByRole("button", { name: "Agent sees what you have open" });
  await eye.click();
  await expect(eye).toHaveAttribute("aria-pressed", "true");
  await expect(eye).toHaveText("notes.txt · selected line 2");
  await startInFolder(page, "Explain this");
  const task = page.getByRole("main", { name: "Task" });
  const sent = task.locator("details", { hasText: "Context sent" }).first();
  await sent.locator("summary").click();
  await expect(sent).toContainText("Side panel tab: files");
  await expect(sent).toContainText(/File: `notes.txt`, lines 1-\d on screen/);
  await expect(sent).toContainText("Selected, line 2:");
  // The switch stays on for every box, and the press turns it off.
  const taskEye = task.getByRole("button", { name: "Agent sees what you have open" });
  await expect(taskEye).toHaveAttribute("aria-pressed", "true");
  await taskEye.click();
  await expect(taskEye).toHaveAttribute("aria-pressed", "false");
});

// A report's Needs you with long options in a narrow window (owner, 2026-12-08):
// each option wraps inside its card, and nothing in the conversation runs
// past its edge or scrolls it sideways, which cut the text at its left.
test("a Needs you card's long options wrap inside the card in a narrow window", { tag: "@look" }, async ({ page }) => {
  const said = "The tests run in the background; I will write the result when they finish.";
  const long = "the implicit module cache can be shared between copies, at the cost of one more rebuild";
  const report = [
    "Measured.",
    "",
    "## Needs you",
    "- Which option should go ahead as a change?",
    "  - Option 2 only: -1.3 GB per copy, no change to app code (recommended)",
    `  - Option 2 plus 3b: -2.0 GB per copy, but ${long}`,
  ].join("\n");
  // The fake agent's answer, as this report: every frame from the core that carries it.
  await page.routeWebSocket(/\/ws/, (ws) => {
    const server = ws.connectToServer();
    server.onMessage((message) => ws.send(String(message).replaceAll(JSON.stringify(said), JSON.stringify(report))));
  });
  await openProject(page, "ovra-tasks-needs-wrap-");
  await startInFolder(page, "Background measure");
  await page.setViewportSize({ width: 720, height: 800 });
  const task = page.getByRole("main", { name: "Task" });
  const card = task.getByTestId("needs-card");
  await expect(card.getByTestId("needs-option")).toHaveCount(2);
  const at = await card.evaluate((el) => {
    const edge = el.getBoundingClientRect().right;
    const log = el.closest("[data-testid=transcript]") as HTMLElement;
    return {
      out: [...el.querySelectorAll("button, input")].filter((b) => b.getBoundingClientRect().right > edge + 1).length,
      sideways: log.scrollWidth - log.clientWidth,
      // The long option takes a second line; the short one keeps one.
      taller:
        (el.querySelectorAll("[data-testid=needs-option]")[1] as HTMLElement).getBoundingClientRect().height -
        (el.querySelector("[data-testid=needs-option]") as HTMLElement).getBoundingClientRect().height,
    };
  });
  expect(at.out).toBe(0);
  expect(at.sideways).toBe(0);
  expect(at.taller).toBeGreaterThan(4);
});
