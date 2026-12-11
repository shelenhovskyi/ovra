import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { callDaemon } from "../daemon";
import { expectSelectsAll } from "../select";
import {
  clickWhenArmed,
  closeLook,
  expect,
  loadProject,
  lookAt,
  openSide,
  pastResult,
  stopAgents,
  test,
} from "../test";

// Reviews in the new window (docs/specs/redesign-list.md, R2 and SD): a task
// that waits for review shows the decision bar in its dock; "Show changes"
// opens the side on its changes, and Keep, Ask for changes and Discard act
// at once with Undo beside the state word. The daemon runs with
// --fake-agent: a Coordinator task starts three parts (docs, tests, lint),
// each asks to write NOTES.md in its copy, then waits for review.
// Approvals are shared by a daemon's projects, so these tests take turns.test.describe.configure({ mode: "serial" });
test.afterEach(({ page }) => stopAgents(page));

/** A repository with README.md committed, made once per worker and copied for each test. */
let template: string | undefined;
function gitTemplate(): string {
  if (template) return template;
  const dir = mkdtempSync(join(tmpdir(), "ovra-review-template-"));
  writeFileSync(join(dir, "README.md"), "teh readme\n");
  const git = (...args: string[]) => execFileSync("git", args, { cwd: dir });
  git("init", "-q", "-b", "main");
  // In the repository, not on the command line: Ovra's own git commits a
  // pull request's work too, and CI has no identity of its own.
  git("config", "user.name", "e2e");
  git("config", "user.email", "e2e@example.invalid");
  git("add", ".");
  git("commit", "-q", "-m", "start");
  template = dir;
  return dir;
}

/** Opens a new git repository with README.md and `files` committed, on the Coordinator page; returns its folder. */
async function openGitProject(page: Page, prefix: string, files: Record<string, string> = {}): Promise<string> {
  const dir = mkdtempSync(join(tmpdir(), prefix));
  cpSync(gitTemplate(), dir, { recursive: true });
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(join(dir, path, ".."), { recursive: true });
    writeFileSync(join(dir, path), text);
  }
  if (Object.keys(files).length > 0) {
    const git = (...args: string[]) => execFileSync("git", args, { cwd: dir });
    git("add", ".");
    git("commit", "-q", "--amend", "--no-edit");
  }
  await page.clock.install();
  await loadProject(page, dir);
  await expect(page.getByRole("main", { name: "Coordinator" })).toBeVisible();
  return dir;
}

/** The text of `path`, or `null` while it does not exist. */
/** Undo of the last Keep or Discard, from the open task's More menu. */
async function undoFromMore(page: Page): Promise<void> {
  await page.getByTestId("task-more").click();
  // The open menu follows the task: Undo comes in at its top once the Keep reached the list, moving
  // the other items down. Wait for it there, so the click lands on Undo and not on what was there.
  const first = page.getByRole("menuitem").first();
  await expect(first).toHaveText(/^Undo /);
  // By its name: the menu can change again between the look and the click, and `first` is what is first then
  // (Access, once).
  await page.getByRole("menuitem", { name: /^Undo / }).click();
}

function readIfThere(path: string): string | null {
  return existsSync(path) ? readFileSync(path, "utf8") : null;
}

/** Starts `text` from the Coordinator's box, run the way `how` names when given. */
async function start(page: Page, text: string, how?: string): Promise<void> {
  if (how) {
    await page.getByRole("button", { name: /^How it runs/ }).click();
    await page.getByRole("menuitemradio", { name: new RegExp(`^${how}`) }).click();
  }
  await page.getByRole("textbox", { name: "Tell the Coordinator what to do" }).fill(text);
  await page.keyboard.press("ControlOrMeta+Enter");
}

/** The list's row named `name`. */
function row(page: Page, name: string): Locator {
  return page.getByRole("navigation", { name: "Tasks" }).getByRole("button", { name: new RegExp(`^${name}`) });
}

/**
 * Allows `count` requests "Wants to change a file", opening in turn each row
 * that waits on one (`rows`: the rows to count; the whole task's row says it waits too).
 */
async function allowWrites(page: Page, count: number, rows: RegExp): Promise<void> {
  const waiting = page.getByRole("navigation", { name: "Tasks" }).getByRole("button", { name: rows });
  const write = page.getByTestId("centre-dock").getByRole("group", { name: "Approval: Wants to change a file" });
  for (let left = count; left > 0; left--) {
    await expect(waiting).toHaveCount(left);
    await waiting.first().click();
    await clickWhenArmed(page, write.getByRole("button", { name: /^Allow once/ }), { goOn: true });
    await expect(waiting).toHaveCount(left - 1);
  }
}

/** Allows `count` parts' requests "Wants to change a file", each from its own row in the task's dock. */
async function allowParts(page: Page, count: number): Promise<void> {
  await row(page, "Write the notes").click();
  const asks = page.getByTestId("centre-dock").getByTestId("task-parts-ask");
  // Parts ask as they start, not at once: on a busy computer the core holds a part queued until another
  // ends (soft balancing), so each answer waits for the next ask rather than for all of them.
  for (let left = count; left > 0; left--)
    await clickWhenArmed(page, asks.getByTestId("parts-ask-row").first().getByRole("button", { name: "Allow once" }));
  // The last answer's result line stands in the rows' place until the clock moves on.
  await pastResult(page, asks);
}

/** The agent `name` opened from its row under its task: its conversation and its dock in the centre. */
async function openPart(page: Page, name: string): Promise<Locator> {
  const list = page.getByRole("navigation", { name: "Tasks" });
  const agent = list.getByTestId("agent-row").filter({ hasText: new RegExp(`^${name},`) });
  // A very large team's agents in their task's own state fold into one line: it shows them. A part
  // that just finished may fold there a moment after its row showed, so the press is tried until it lands.
  const alike = list.locator("[data-testid=agents-alike]:not([aria-expanded=true])");
  await expect(async () => {
    if (await alike.isVisible()) await alike.click({ timeout: 500 });
    await agent.click({ timeout: 500 });
  }).toPass({ intervals: [50] });
  return page.getByRole("main", { name: "Task" });
}

/**
 * Picks `item` from the bar's More menu. While the task's lead takes a turn (a part's report wakes it) the
 * decision bar steps aside, as no Keep shows while an agent works, and its open menu goes with it: the menu
 * opens again once the bar is back, as a person would open it again.
 */
async function fromMore(page: Page, bar: Locator, item: string | RegExp): Promise<void> {
  const pick = page.getByRole("menuitem", { name: item });
  await expect(async () => {
    if (!(await pick.isVisible())) await bar.getByRole("button", { name: "More" }).click({ timeout: 500 });
    await pick.click({ timeout: 500 });
  }).toPass({ intervals: [25] });
}

/** Show changes from the bar: its own button where it takes Keep's place (a split task), else in More. */
async function showChanges(page: Page, bar: Locator): Promise<void> {
  const own = bar.getByTestId("review-show-changes");
  if (await own.isVisible()) return own.click();
  await fromMore(page, bar, "Show changes");
}

/** Discard waits in the bar's More. */
async function discard(page: Page, bar: Locator): Promise<void> {
  await fromMore(page, bar, "Discard");
}

test("a task's part shows its changes beside it, over a narrow window, and its Discard acts at once", async ({
  page,
}) => {
  const dir = await openGitProject(page, "ovra-review-parts-");
  await start(page, "Write the notes");
  await allowParts(page, 3);
  const side = page.getByTestId("side");

  // A part's conversation opens in the centre from its row; its work waits as "Ready to look at" at its end.
  let chat = await openPart(page, "docs");
  await expect(chat).toContainText("Write the docs notes.");
  await expect(chat.getByTestId("ready-card")).toBeVisible();
  // The part's conversation selects whole too, its step lines with its words.
  await expectSelectsAll(page, chat.getByTestId("transcript"));
  // The side's Changes show the part's changes, the list keeping its names beside them (owner, 2026-12-03).
  await page.getByTestId("side-tab-changes").click();
  const review = side.getByTestId("review-tab");
  await expect(review).toContainText("Notes from a worker.");
  const list = page.getByRole("navigation", { name: "Tasks" });
  expect((await list.boundingBox())?.width).toBeGreaterThan(200);
  const wide = page.viewportSize();
  await page.setViewportSize({ width: 960, height: 700 });
  // In a narrow window the side keeps the task's decision with the changes.
  await expect(side.getByTestId("side-dock").getByTestId("review-decision")).toBeVisible();
  // There the changes open over the window on their first file, with the decision and More in one row.
  await side.getByRole("button", { name: "Hide the side" }).click();
  await page.getByTestId("side-tab-changes").click();
  const over = page.getByTestId("side-over");
  await expect(over.getByRole("region", { name: "NOTES.md" })).toBeVisible();
  const bar = over.getByTestId("review-decision");
  await expect(bar).toBeVisible();
  await expect(bar.getByRole("button", { name: "Discard" })).toHaveCount(0);
  await bar.getByRole("button", { name: "More" }).click();
  await expect(page.getByRole("menuitem", { name: "Discard" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menuitem", { name: "Discard" })).toBeHidden();
  // Its key puts them back beside the conversation, and they open so from then on.
  await page.keyboard.press("ControlOrMeta+Shift+Enter");
  await expect(over).toBeHidden();
  if (wide) await page.setViewportSize(wide);

  // Discard of a separate copy acts at once: Undo brings the work back for a day.
  chat = await openPart(page, "tests");
  await expect(chat).toContainText("Write the tests notes.");
  const look = await lookAt(page, chat);
  await discard(page, look.getByTestId("review-decision"));
  await closeLook(page);
  await expect(chat.getByTestId("ready-card")).toHaveCount(0);
  expect(readIfThere(join(dir, "NOTES.md"))).toBeNull();
});

test("a task's parts are kept with Undo after the Keep, and sent back for changes", { tag: "@journey" }, async ({
  page,
}) => {
  const dir = await openGitProject(page, "ovra-review-parts-");
  await start(page, "Write the notes");
  await allowParts(page, 3);
  // Ask for changes closes the window and puts the person in the part's own reply box; the rework shows in
  // the same review once the write is allowed. First: once docs is kept, lint's first notes (the same lines)
  // would already be in the project, and Ovra closes such work by itself.
  let chat = await openPart(page, "lint");
  await expect(chat).toContainText("Write the lint notes.");
  let look = await lookAt(page, chat);
  await look.getByRole("button", { name: "Ask for changes" }).click();
  await expect(look).toBeHidden();
  const field = chat.getByTestId("task-composer").getByRole("textbox");
  await expect(field).toBeFocused();
  await field.fill("Say what lint checks.");
  await page.keyboard.press("Enter");
  const rework = chat.getByRole("group", { name: "Approval: Wants to change a file" });
  await clickWhenArmed(page, rework.getByRole("button", { name: /^Allow once/ }), { goOn: true });
  await expect(chat).toContainText("Reworked NOTES.md.");

  chat = await openPart(page, "docs");
  look = await lookAt(page, chat);
  await expect(look.getByTestId("look-summary")).toContainText("Wrote NOTES.md.");
  await look.getByRole("button", { name: /^Keep changes/ }).click();
  await expect.poll(() => readIfThere(join(dir, "NOTES.md")), { intervals: [25] }).toBe("Notes from a worker.\n");
  await closeLook(page);
  // Undo, in the task's More menu and never where Keep was, takes the Keep back; it can be kept again.
  await undoFromMore(page);
  await expect.poll(() => readIfThere(join(dir, "NOTES.md")), { intervals: [25] }).toBeNull();
  chat = await openPart(page, "docs");
  look = await lookAt(page, chat);
  await clickWhenArmed(page, look.getByRole("button", { name: /^Keep changes/ }));
  await expect.poll(() => readIfThere(join(dir, "NOTES.md")), { intervals: [25] }).toBe("Notes from a worker.\n");
  await closeLook(page);

  chat = await openPart(page, "lint");
  look = await lookAt(page, chat);
  await look.getByRole("tab", { name: /^Changes/ }).click();
  await expect(look.getByRole("tabpanel")).toContainText("Notes reworked after your comment.");
  // The project moved on with the docs part's Keep, on the same line: no Bring in. Keep merges what it can and
  // leaves only that file for the person, naming the part kept first.
  await expect(look.getByTestId("review-bring-in")).toHaveCount(0);
  await look.getByTestId("review-keep").click();
  await expect(look).toContainText("NOTES.md (you kept docs's version of it first)");
  await expect(look.getByRole("button", { name: "Use the agent's version" })).toBeVisible();
  expect(readIfThere(join(dir, "NOTES.md"))).toBe("Notes from a worker.\n");
});

test("a split task's parts are kept together from the Look window, once their changes were on screen", async ({
  page,
}) => {
  const dir = await openGitProject(page, "ovra-review-keep-all-");
  await start(page, "Write the notes");
  await allowParts(page, 3);
  const dock = page.getByTestId("centre-dock");
  await row(page, "Write the notes").click();
  // The field to the Coordinator stays free under the work; Ask for changes in the Look window puts the focus in it.
  const field = dock.getByRole("textbox", { name: /^Message to/ });
  await expect(field).toBeVisible();
  let look = await lookAt(page);
  await look.getByRole("button", { name: "Ask for changes" }).click();
  await expect(look).toBeHidden();
  await expect(field).toBeFocused();
  // Keep all waits until each part's changes were on screen: Show changes stands in its place and turns to the
  // next part not seen yet, one agent at a time.
  look = await lookAt(page);
  for (const part of ["docs", "tests", "lint"]) {
    await look.getByTestId("review-show-changes").click();
    await expect(look.getByRole("tab", { name: /^Changes/ })).toHaveAttribute("aria-selected", "true");
    await expect(look.getByRole("button", { name: part, pressed: true })).toBeVisible();
    await expect(look.getByRole("tabpanel")).toContainText("Notes from a worker.");
  }
  // The three parts wrote the same lines: each Keep merges with the one before it.
  await look.getByRole("button", { name: "Keep all 3" }).click();
  await expect.poll(() => readIfThere(join(dir, "NOTES.md")), { intervals: [25] }).toBe("Notes from a worker.\n");
  await expect(look).toBeHidden();
});

test("one agent's copy is explained, gets a second opinion and is kept from the keyboard", async ({ page }) => {
  const dir = await openGitProject(page, "ovra-review-own-");
  await start(page, "Write the notes", "One agent");
  await allowWrites(page, 1, /Wants approval/);
  // It wrote its own copy, not the project's folder.
  expect(readIfThere(join(dir, "NOTES.md"))).toBeNull();
  let look = await lookAt(page);
  const bar = look.getByTestId("review-decision");
  await showChanges(page, bar);
  const review = look.getByRole("tabpanel");

  // Explain: a read-only agent's plain words, on the summary of the changes.
  await fromMore(page, bar, "Explain in plain words");
  await review.getByRole("button", { name: /^Summary/ }).click();
  await expect(review).toContainText("Adds a line about the agent's work.");
  // Second opinion: another agent lists problems on the summary; sending one puts it in the task's reply box.
  await fromMore(page, bar, /^Second opinion from/);
  const opinion = review.getByTestId("inbox-opinion");
  await expect(opinion).toContainText("The note does not say which worker wrote it.");
  await opinion.getByTestId("inbox-opinion-send").click();
  await expect(look).toBeHidden();
  const field = page.getByTestId("centre-dock").getByTestId("task-composer").getByRole("textbox");
  await expect(field).toHaveValue(
    "A second opinion found this in NOTES.md:1: The note does not say which worker wrote it.",
  );
  await field.fill("");

  // Keep from the keyboard (Mod+Shift+K) in the Look window.
  look = await lookAt(page);
  await expect(look.getByRole("button", { name: /^Keep changes/ })).toHaveAttribute("aria-disabled", "false");
  await page.keyboard.press("ControlOrMeta+Shift+K");
  await expect.poll(() => readIfThere(join(dir, "NOTES.md")), { intervals: [25] }).toBe("Notes from a worker.\n");
  await expect(look).toBeHidden();
});

test("with Keep changes set to Automatically, a finished copy lands by itself and Undo takes it back", async ({
  page,
  daemon,
}) => {
  // The daemon's other tests keep changes themselves (tests/e2e/daemon.ts).
  await callDaemon(daemon, "review.set_auto_keep", { on: true });
  try {
    const dir = await openGitProject(page, "ovra-review-auto-");
    await start(page, "Write the notes", "One agent");
    await allowWrites(page, 1, /Wants approval/);
    await expect.poll(() => readIfThere(join(dir, "NOTES.md")), { intervals: [25] }).toBe("Notes from a worker.\n");
    const task = page.getByRole("main", { name: "Task" });
    await expect(task.getByText("Kept automatically", { exact: true })).toBeVisible();
    // Not seen yet: a dim eye at its row's end, which opens the Look window, saying so with Undo.
    const eye = page.getByRole("navigation", { name: "Tasks" }).locator("[data-eye=kept]");
    await eye.click();
    const look = page.getByTestId("look");
    await expect(look.getByTestId("look-footer")).toContainText("Kept on its own.");
    await look.getByTestId("review-undo").click();
    await expect.poll(() => readIfThere(join(dir, "NOTES.md")), { intervals: [25] }).toBeNull();
    // Undone, it waits for the person's own Keep, there and at the end of its conversation.
    await expect(look.getByTestId("review-keep")).toBeVisible();
    await closeLook(page);
    await expect(task.getByTestId("ready-card")).toBeVisible();
  } finally {
    await callDaemon(daemon, "review.set_auto_keep", { on: false });
  }
});

// The daemon's fake forge has the project's own branches on `origin`, and
// gives each pull request three checks: build passed, test failed, lint runs.
test("a copy's changes open as a draft pull request whose checks show with its changes", async ({ page }) => {
  await openGitProject(page, "ovra-review-pr-");
  await start(page, "Write the notes", "One agent");
  await allowWrites(page, 1, /Wants approval/);
  const look = await lookAt(page);
  await fromMore(page, look.getByTestId("review-decision"), "Push and open a pull request…");

  const dialog = page.getByRole("dialog", { name: "Open pull request" });
  await expect(dialog.getByRole("list", { name: "Files in the pull request" })).toContainText("NOTES.md");
  await expect(dialog.getByTestId("pr-where")).toContainText("Signed in as octo on github.com");
  await expect(dialog.getByRole("textbox", { name: "Base branch" })).toHaveValue("main");
  await expect(dialog.getByRole("textbox", { name: "Title" })).toHaveValue("Wrote NOTES.md.");
  await expect(dialog.getByRole("checkbox", { name: "Draft" })).toBeChecked();
  await dialog.getByRole("textbox", { name: "Title" }).fill("Add the notes");
  await dialog.getByRole("button", { name: "Create pull request" }).click();
  await expect(dialog).toBeHidden();
  await closeLook(page);

  // The task says its check failed; its changes' summary in the side has the pull request and its checks.
  const task = page.getByRole("main", { name: "Task" });
  await expect(task).toContainText("Check failed");
  await task.getByTestId("centre-side").click();
  const review = page.getByTestId("side").getByTestId("review-tab");
  await expect(review.getByTestId("pr-chip")).toHaveText(/^PR #\d+ · draft · 1 of 3 checks passed$/);
  const checks = review.getByRole("list", { name: "Checks" });
  await expect(checks.getByRole("listitem")).toHaveText([/Passed\s*build/, /Failed\s*test/, /Running\s*lint/]);
  await expect(checks.getByRole("button", { name: "Send the log of test to the agent" })).toBeVisible();
});

test("a research task changes nothing, its report is saved as a doc, and a schedule runs one", async ({ page }) => {
  const dir = await openGitProject(page, "ovra-review-research-");
  await start(page, "How does the readme read?", "Research only");
  // The fake agent asks to run `ls -la` and edit README.md: research refuses both without asking.
  await row(page, "How does the readme read").click();
  const task = page.getByRole("main", { name: "Task" });
  const save = task.getByRole("button", { name: "Save as doc" });
  await expect(save).toBeVisible();
  await save.click();
  const day = new Date().toISOString().slice(0, 10);
  const path = `docs/research/${day}-how-does-the-readme-read.md`;
  await expect(task.getByTestId("task-report")).toContainText(`Saved as ${path}`);
  expect(readIfThere(join(dir, path))).toContain("# How does the readme read?");
  expect(readFileSync(join(dir, "README.md"), "utf8")).toBe("teh readme\n");

  // A schedule, once switched on in Settings, runs the same kind of task.
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  const panes = settings.getByRole("navigation", { name: "Settings panes" });
  // Schedules are an extra: off by default, and no Schedules pane until it is on.
  await panes.getByRole("button", { name: "Extras" }).click();
  const toggle = settings.getByTestId("schedules-switch");
  await expect(toggle).not.toBeChecked();
  await expect(panes.getByRole("button", { name: "Schedules" })).toHaveCount(0);
  await toggle.check();
  try {
    await settings.getByRole("button", { name: "Set up schedules" }).click();
    const pane = settings.getByTestId("schedules-pane");
    await pane.getByRole("button", { name: "Add schedule" }).click();
    await pane.getByLabel("Name").fill("Nightly check");
    await pane.getByLabel("What to do").fill("How does the readme read?");
    // Twelve hours away, so the clock leaves it alone during the test.
    const hour = String((new Date().getHours() + 12) % 24).padStart(2, "0");
    await pane.getByLabel("Time", { exact: true }).fill(`${hour}:00`);
    await pane.getByRole("button", { name: "Add schedule" }).click();
    const schedule = pane.getByTestId("schedule-row");
    await expect(schedule).toContainText("Every day at");
    await expect(schedule.getByTestId("schedule-next")).toContainText("Next run");
    await schedule.getByRole("button", { name: "Run now" }).click();
    await expect(schedule.getByTestId("schedule-last")).toContainText("Last run started");
    await page.keyboard.press("ControlOrMeta+Comma");
    await expect(page.getByRole("navigation", { name: "Tasks" })).toContainText("Nightly check");
  } finally {
    // The daemon is shared: other tests see Settings as they expect.
    await page.keyboard.press("ControlOrMeta+Comma");
    await panes.getByRole("button", { name: "Extras" }).click();
    await settings.getByTestId("schedules-switch").uncheck();
  }
});

// Worktree setup (docs/specs/worktree-setup.md): steps new to the project
// wait for the person's Allow; the fake dev servers then run a setup step
// named `fail` as a failure, so each part stays preparing with the failed
// step until the person starts it anyway.
test("a part's new setup waits for Allow, then fails, and Start anyway starts it", async ({ page }) => {
  const setup = { setup: [{ command: ["pnpm", "install"] }, { command: ["fail"] }] };
  await openGitProject(page, "ovra-review-setup-", { ".ovra/worktree.json": JSON.stringify(setup) });
  await start(page, "Write the notes");
  // Nothing of a cloned project's setup runs before the person saw it.
  const lead = row(page, "Write the notes");
  await expect(lead).toContainText("Wants approval");
  await lead.click();
  const task = page.getByRole("main", { name: "Task" });
  const prepared = task.getByTestId("worker-setup");
  await expect(prepared.getByTestId("worker-setup-steps")).toHaveText("pnpm install\nfail");
  await prepared.getByRole("button", { name: "Allow and run" }).click();
  // A part whose setup failed: its task's row says so, and its page says where.
  await expect(lead).toContainText("Setup failed");
  await expect(prepared.getByTestId("worker-setup-failed")).toHaveText("Step 2 of 2: fail exited with code 1");
  await prepared.getByRole("button", { name: "Show output" }).click();
  await expect(prepared.getByTestId("worker-setup-log")).toHaveText("fake fail");
  await expect(prepared.getByRole("button", { name: "Retry" })).toBeVisible();
  // Every part runs the same setup: the one started anyway is the one that leaves.
  const started = task.locator(`[data-session="${await prepared.getAttribute("data-session")}"]`);
  await prepared.getByRole("button", { name: "Start anyway" }).click();
  // The part's agent starts in its copy and asks to write its notes: Details opens it, its card, in the centre.
  await page.getByTestId("centre-dock").getByRole("button", { name: "Details" }).click();
  const write = task.getByRole("group", { name: "Approval: Wants to change a file" });
  await clickWhenArmed(page, write.getByRole("button", { name: /^Allow once/ }), { goOn: true });
  await expect(started).toHaveCount(0);
});
test("a task in your folder: files that can run code and git hooks need a look before Keep", async ({ page }) => {
  const dir = await openGitProject(page, "ovra-review-protected-");
  await start(page, "Fix the typo", "In my folder");
  await row(page, "Fix the typo").click();
  const dock = page.getByTestId("centre-dock");
  for (const head of ["Wants to run a command", "Wants to change a file"])
    await clickWhenArmed(
      page,
      dock.getByRole("group", { name: `Approval: ${head}` }).getByRole("button", { name: "Deny", exact: true }),
      { goOn: true },
    );
  const task = page.getByRole("main", { name: "Task" });
  await expect(task.getByText("Claude: Done.")).toBeVisible();

  // Not the agent's file tools: the person (here the test) writes these.
  writeFileSync(join(dir, ".envrc"), "echo hi\n");
  writeFileSync(join(dir, ".mcp.json"), "{}\n");
  writeFileSync(join(dir, ".git/hooks/pre-commit"), "#!/bin/sh\n");
  // The work waits at the end of the conversation; the Look window says what Keep waits for.
  const look = await lookAt(page);
  await expect(look).toContainText("Look at 2 files first: they can run code or change agent rules.");
  await look.getByRole("button", { name: "Show changes" }).click();
  const review = look.getByRole("tabpanel");
  // Changes open on the first file; the summary of the changes has what Keep leaves alone.
  await review.getByRole("button", { name: /^Summary/ }).click();
  await expect(review).toContainText(
    "Git's settings changed while this task ran: .git/hooks/pre-commit (added). Git hooks run programs when you commit or push",
  );
  await expect(review).toContainText("Keep and Discard don't touch them.");
  await expect(look).toContainText("These changes are already in your folder; Keep accepts them.");
  // Keep waits until each of those files was on screen.
  const keep = look.getByRole("button", { name: /^Keep changes/ });
  await expect(keep).toHaveAttribute("aria-disabled", "true");
  for (const path of [".envrc", ".mcp.json"]) {
    await review.locator(`button[title="${path}"]`).click();
    await expect(review.getByRole("region", { name: path })).toBeVisible();
  }
  await expect(keep).toHaveAttribute("aria-disabled", "false");
  await keep.click();
  await expect(look).toBeHidden();
  await expect(task.getByTestId("ready-card")).toHaveCount(0);
  expect(existsSync(join(dir, ".envrc"))).toBe(true);
  expect(existsSync(join(dir, ".git/hooks/pre-commit"))).toBe(true);
});

test("an agent's answer ends with a three-line summary, and Earlier tasks finds it once archived", async ({ page }) => {
  await openGitProject(page, "ovra-review-history-");
  const word = `zebra${Date.now()}`;
  await start(page, `Write a README.md about ${word}`, "In my folder");
  await row(page, "Write a README.md").click();
  const task = page.getByRole("main", { name: "Task" });
  const summary = task.getByTestId("transcript");
  await expect(summary).toContainText(/Done: wrote README\.md\s*Checked: every command in it ran\s*Left: Nothing/);

  // Archived, it leaves the list; Earlier tasks finds it by a word in any case.
  await task.getByRole("button", { name: "More" }).click();
  await page.getByRole("menuitem", { name: "Archive" }).click();
  await expect(row(page, "Write a README.md")).toHaveCount(0);
  await page.getByRole("navigation", { name: "Tasks" }).getByRole("button", { name: "Older" }).click();
  const earlier = page.getByTestId("sheet");
  await earlier.getByRole("searchbox", { name: "Search earlier tasks" }).fill(word.toUpperCase());
  const found = earlier.getByRole("button", { name: new RegExp(`Write a README\\.md about ${word}`) });
  await expect(found).toHaveCount(1);
  await expect(found).toContainText("Archived");
  await found.click();
  await expect(summary).toContainText(`Write a README.md about ${word}`);
  await expect(summary).toContainText(/Done: wrote README\.md/);
});

test("go back to a message: its file is gone and the message is back in the box; undo brings it back, and the whole task undoes from its decision", async ({
  page,
}) => {
  // Tasks that start with "Checkpoint" write one.txt, then two.txt on the reply.
  const dir = await openGitProject(page, "ovra-review-checkpoints-");
  await start(page, "Checkpoint: write one", "In my folder");
  await row(page, "Checkpoint").click();
  const task = page.getByRole("main", { name: "Task" });
  const dock = page.getByTestId("centre-dock");
  const write = dock.getByRole("group", { name: "Approval: Wants to change a file" });
  await clickWhenArmed(page, write.getByRole("button", { name: /^Allow once/ }), { goOn: true });
  await expect.poll(() => readIfThere(join(dir, "one.txt")), { intervals: [25] }).toBe("one.txt from the agent\n");
  // Its changes wait to be looked at: Ask for changes there puts the person in the reply box to tell it more.
  const look = await lookAt(page);
  await look.getByRole("button", { name: "Ask for changes" }).click();
  const field = task.getByRole("textbox", { name: "Message to Claude" });
  await expect(field).toBeFocused();
  await field.fill("Now write two");
  await page.keyboard.press("Enter");
  await clickWhenArmed(page, write.getByRole("button", { name: /^Allow once/ }), { goOn: true });
  await expect.poll(() => readIfThere(join(dir, "two.txt")), { intervals: [25] }).toBe("two.txt from the agent\n");

  // From the keyboard: the quiet action shows on focus, and it asks nothing. The turn ends
  // first: its last lines would otherwise redraw the transcript under the focused button.
  await expect(task.getByTestId("transcript")).toContainText("Wrote two.txt.");
  const back = task.getByRole("button", { name: "Go back to here" });
  await expect(back).toHaveCount(2);
  await back.nth(1).focus();
  await expect(back.nth(1)).toBeFocused();
  await page.keyboard.press("Enter");
  const result = task.getByTestId("task-went-back");
  await expect(result).toContainText("Set back: two.txt.");
  // Outside the log that scrolls, the line keeps its own room above the dock.
  const [line, under] = await Promise.all([
    result.locator("p").boundingBox(),
    page.getByTestId("centre-dock").boundingBox(),
  ]);
  expect(
    (under?.y ?? 0) - ((line?.y ?? 0) + (line?.height ?? 0)),
    "room between the line and the dock",
  ).toBeGreaterThanOrEqual(8);
  expect(readIfThere(join(dir, "two.txt"))).toBeNull();
  expect(readIfThere(join(dir, "one.txt"))).toBe("one.txt from the agent\n");
  await expect(task.getByRole("textbox", { name: "Message to Claude" })).toHaveValue("Now write two");
  const fold = task.getByTestId("set-back-divider");
  await expect(fold).toContainText(/later messages? \(undone\)/);
  await fold.getByRole("button", { name: "Undo", exact: true }).click();
  await expect(result).toContainText("Put back: two.txt.");
  expect(readIfThere(join(dir, "two.txt"))).toBe("two.txt from the agent\n");
  await expect(task.getByTestId("set-back-divider")).toBeHidden();

  // The whole task, from the Look window: Discard puts the folder back as it was, and Undo in More brings it back.
  await discard(page, (await lookAt(page)).getByTestId("review-decision"));
  await closeLook(page);
  await expect
    .poll(() => [readIfThere(join(dir, "one.txt")), readIfThere(join(dir, "two.txt"))], { intervals: [25] })
    .toEqual([null, null]);
  await undoFromMore(page);
  await expect.poll(() => readIfThere(join(dir, "one.txt")), { intervals: [25] }).toBe("one.txt from the agent\n");
});

test("a folder task's part is undone in the editor, from the line above it", async ({ page }) => {
  // The "Checkpoint" agent writes one.txt over what is there.
  const dir = await openGitProject(page, "ovra-review-parts-", { "one.txt": "first\nsecond\n" });
  await start(page, "Checkpoint: write one", "In my folder");
  await row(page, "Checkpoint").click();
  const write = page.getByTestId("centre-dock").getByRole("group", { name: "Approval: Wants to change a file" });
  await clickWhenArmed(page, write.getByRole("button", { name: /^Allow once/ }), { goOn: true });
  await expect(page.getByTestId("ready-card")).toBeVisible();

  const code = await openSide(page, { tab: "files", width: "full" });
  await code.getByRole("treeitem", { name: /one\.txt/ }).dblclick();
  await page.keyboard.press("ControlOrMeta+Alt+E");
  const part = code.getByTestId("agent-part");
  await expect(part).toHaveAttribute("aria-label", "Claude: 1 line added, 2 lines removed");
  await part.getByRole("button", { name: /^Undo this part/ }).click();
  await expect(part).toHaveCount(0);
  await expect.poll(() => readIfThere(join(dir, "one.txt")), { intervals: [25] }).toBe("first\nsecond\n");
  await expect(code.locator(".cm-line").first()).toHaveText("first");
});

test("a long review diff draws the lines near the screen, keeps comments and copies a selection over all of them", async ({
  page,
}) => {
  await openGitProject(page, "ovra-review-huge-");
  // The fake agent writes huge-review.ts, 3,000 lines.
  await start(page, "Huge 1: a long review", "One agent");
  await allowWrites(page, 1, /Wants approval/);
  // Opened once the work waits for review, the side shows its changes; opened while it works, it keeps to Activity.
  await expect(page.getByTestId("ready-card")).toBeVisible();
  await page.getByTestId("centre-side").click();
  const side = page.getByTestId("side");
  const diff = side.getByTestId("hunk-diff");
  const rows = diff.locator("[data-at]");
  await expect(rows.first()).toContainText("export const row0");
  await expect.poll(() => rows.count(), { intervals: [25] }).toBeLessThan(400);

  // A comment's line stays drawn, wherever the diff is scrolled.
  await diff.getByRole("button", { name: "Comment on added line 2", exact: true }).click();
  await diff.getByRole("textbox").fill("Name it better.");
  await diff.getByTestId("line-comment-add").click();
  await expect(diff.getByTestId("line-comment")).toContainText("Name it better.");

  const copied = await diff.evaluate(async (view) => {
    let scroller: HTMLElement | null = view;
    while (
      scroller &&
      !(scroller.scrollHeight > scroller.clientHeight && /auto|scroll/.test(getComputedStyle(scroller).overflowY))
    )
      scroller = scroller.parentElement;
    if (!scroller) throw new Error("nothing scrolls");
    const frame = () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
    const code = (at: number) => {
      const text = view.querySelector(`[data-at="${at}"] .code`) as Node;
      return document.createTreeWalker(text, NodeFilter.SHOW_TEXT).nextNode() as Node;
    };
    // Once coloured: colouring fills the code again, which would move the selection.
    for (let i = 0; i < 200 && !view.querySelector('[data-at="4"] .code span'); i++) await frame();
    const selection = document.getSelection() as Selection;
    selection.setBaseAndExtent(code(4), 2, code(5), 3);
    await frame();
    for (let i = 0; i < 40 && !view.querySelector('[data-at="2999"]'); i++) {
      scroller.scrollTop = scroller.scrollHeight;
      await frame();
    }
    selection.extend(code(2999), 5);
    const data = new DataTransfer();
    code(2999).parentElement?.dispatchEvent(new ClipboardEvent("copy", { clipboardData: data, bubbles: true }));
    return {
      text: data.getData("text/plain"),
      drawn: view.querySelectorAll("[data-at]").length,
      comment: !!view.querySelector("[data-testid=line-comment]"),
    };
  });
  expect(copied.drawn).toBeLessThan(400);
  expect(copied.comment).toBe(true);
  const lines = copied.text.split("\n");
  expect(lines).toHaveLength(2996);
  expect(lines[0]).toBe('port const row4 = { id: 4, name: "row 4", enabled: true };');
  expect(lines.at(-1)).toBe("expor");

  // Mark as read is the file's, not the lines': it still marks the file.
  await side.getByTestId("review-mark-read").click();
  await expect(side.getByTestId("review-mark-read")).toHaveAttribute("aria-pressed", "true");
});
