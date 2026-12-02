import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import type { Page } from "@playwright/test";
import { addProject, clickWhenArmed, expect, expectAccessible, loadProject, stopAgents, tabTo, test } from "../test";

// The daemon runs with --fake-agent: every session asks to run `ls -la` and to
// edit README.md, then waits; each reply asks to run `git status`. A task's
// coordinator starts three workers, and each asks to write NOTES.md in its
// worktree, then asks for review.
// Approvals are shared by all projects, so these tests take turns, and each
// stops its agents when it ends: one that asks again later would put its card
// before the next test's own.
test.describe.configure({ mode: "serial" });
test.afterEach(({ page }) => stopAgents(page));

/** Approvals wait 500 ms before they can be answered; skip that wait. */
async function arm(page: Page): Promise<void> {
  await page.clock.fastForward(600);
}

async function openProject(page: Page, prefix: string, url = process.env.OVRA_URL): Promise<void> {
  if (!url) throw new Error("OVRA_URL is not set; globalSetup did not run");
  const dir = mkdtempSync(join(tmpdir(), prefix));
  writeFileSync(join(dir, "README.md"), "teh readme\n");
  await page.clock.install();
  await loadProject(page, dir, url);
  await expect(page.getByRole("treeitem", { name: /README\.md/ })).toBeVisible();
}

/** The text of `path`, or `null` while it does not exist. */
function readIfThere(path: string): string | null {
  return existsSync(path) ? readFileSync(path, "utf8") : null;
}

/**
 * A repository with README.md committed, made once per worker and copied
 * for each test: four git processes less per test.
 */
let template: string | undefined;
function gitTemplate(): string {
  if (template) return template;
  const dir = mkdtempSync(join(tmpdir(), "ovra-agents-template-"));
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

/** Opens a new git repository with README.md and `files` committed; returns its folder. */
async function openGitProject(page: Page, prefix: string, files: Record<string, string> = {}): Promise<string> {
  const url = process.env.OVRA_URL;
  if (!url) throw new Error("OVRA_URL is not set; globalSetup did not run");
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
  await loadProject(page, dir, url);
  await expect(page.getByRole("treeitem", { name: /README\.md/ })).toBeVisible();
  return dir;
}

// The phase 3 gate (3.E): a task, three workers, three diffs in Reviews; keep
// one, discard one, comment on one.
test("a task's three workers wait in Reviews to be kept, discarded or sent back", async ({ page }) => {
  // Workers need a git repository for their worktrees.
  const dir = await openGitProject(page, "ovra-agents-task-");

  await page.getByRole("textbox", { name: "Describe a task" }).fill("Write the notes");
  await page.getByTestId("agent-mode").click();
  await page.getByRole("menuitemradio", { name: /^Split into parts/ }).click();
  await page.getByRole("button", { name: "Start", exact: true }).click();

  // Each worker asks to write its notes; the person allows all three. One
  // card at a time, the others wait on one line.
  const approvals = page.getByTestId("approvals");
  await expect(approvals.getByTestId("approvals-more")).toHaveText("2 more requests");
  await expect(approvals.locator("[data-request]")).toHaveCount(1);
  // On the task list the cards sit at the column's top (in a task, in its
  // conversation): Hide gives the room back at once, and the toast says what waits.
  await page.getByTestId("agent-session").getByRole("button", { name: "All tasks" }).click();
  await approvals.getByRole("button", { name: "Hide" }).click();
  await expect(page.getByTestId("toast")).toContainText("3 requests need you");
  expect((await approvals.boundingBox())?.height).toBeLessThan(48);
  await approvals.getByRole("button", { name: "Show" }).click();
  await expect(page.getByTestId("toast").filter({ hasText: /needs? you/ })).toHaveCount(0);
  for (let allowed = 0; allowed < 3; allowed++) {
    const card = approvals.getByRole("group", { name: "Write NOTES.md" }).first();
    await expect(card).toBeVisible();
    // The workers' requests arrive one by one, and each arrival restarts the wait.
    await clickWhenArmed(page, card.getByRole("button", { name: "Allow" }));
  }
  await expect(approvals).toContainText("Nothing waits for your approval.");

  await page.keyboard.press("Alt+Shift+R");
  const inbox = page.getByTestId("inbox");
  const items = inbox.getByRole("navigation", { name: "Review items" }).getByRole("button");
  await expect(items).toHaveCount(3);
  for (const index of [0, 1, 2]) {
    await items.nth(index).click();
    const item = inbox.getByTestId("inbox-item");
    await expect(item.locator(".summary")).toHaveText("Wrote NOTES.md.");
    await expect(item.getByRole("list", { name: "Changed files" })).toContainText("NOTES.md");
    await expect(item.getByTestId("inbox-diff")).toContainText("Notes from a worker.");
  }

  const item = inbox.getByTestId("inbox-item");
  const pick = async (worker: string) => {
    await items.filter({ hasText: worker }).click();
    await expect(item.getByRole("heading", { level: 3 })).toContainText(worker);
  };
  // Keep the docs worker's notes: they land in the main checkout.
  await pick("docs");
  await item.getByRole("button", { name: "Keep changes" }).click();
  await expect.poll(() => readIfThere(join(dir, "NOTES.md"))).toBe("Notes from a worker.\n");

  // Discard the tests worker's notes, after the confirmation.
  await pick("tests");
  await item.getByRole("button", { name: "Discard…" }).click();
  await item.getByRole("button", { name: "Discard the changes" }).click();
  // A decision moves on to the next open item; the decided ones say how.
  await pick("docs");
  await expect(item.locator(".state")).toHaveText("Kept");
  await pick("tests");
  await expect(item.locator(".state")).toHaveText("Discarded");
  await expect.poll(() => readIfThere(join(dir, "NOTES.md"))).toBe("Notes from a worker.\n");

  // Send the lint worker back with a comment; its rework shows in the same
  // review once the person allows the write.
  await pick("lint");
  await item.getByRole("button", { name: "Ask for changes" }).click();
  await item.getByRole("textbox", { name: "Comment" }).fill("Say what lint checks.");
  await item.getByRole("button", { name: /^Send comment/ }).click();
  await expect(item.getByRole("textbox", { name: "Comment" })).toBeHidden();
  const rework = approvals.getByRole("group", { name: "Write NOTES.md" });
  await expect(rework).toBeVisible();
  await arm(page);
  await rework.getByRole("button", { name: "Allow" }).click();
  await expect(item.locator(".summary")).toHaveText("Reworked NOTES.md.");
  await expect(item.getByTestId("inbox-diff")).toContainText("Notes reworked after your comment.");
  // Waiting again: the usual state, so no label repeats it.
  await expect(item.locator(".state")).toHaveCount(0);
  await expect(item.getByRole("button", { name: "Keep changes" })).toBeVisible();
});

// One agent in its own copy: no coordinator, one worktree, kept from Reviews.
test("one agent works on its own copy and its change is kept from Reviews, all from the keyboard", async ({ page }) => {
  // The second opinion is turned on in Settings > Agents; here before the page loads.
  await page.addInitScript(() => localStorage.setItem("ovra.agents.prefs", JSON.stringify({ secondOpinion: true })));
  const dir = await openGitProject(page, "ovra-agents-own-");
  await page.getByRole("textbox", { name: "Describe a task" }).fill("Write the notes");
  // The mode menu: Tab to it, open it with Enter, pick with the arrows.
  await page.keyboard.press("Tab");
  await expect(page.getByTestId("agent-mode")).toBeFocused();
  await page.keyboard.press("Enter");
  const own = page.getByRole("menuitemradio", { name: /^Separate copy/ });
  await expect(page.getByRole("menuitemradio", { checked: true })).toBeFocused();
  await expectAccessible(page, "with the mode menu open");
  await expect(async () => {
    await page.keyboard.press("ArrowDown");
    await expect(own).toBeFocused({ timeout: 100 });
  }).toPass({ intervals: [0] });
  await page.keyboard.press("Enter");
  await expect(page.locator("#agent-mode-hint")).toContainText("Works on a copy");
  // The choice gives focus back to the menu button; Start is further on.
  await expect(page.getByTestId("agent-mode")).toBeFocused();
  await tabTo(page, page.getByRole("button", { name: "Start", exact: true }));
  await page.keyboard.press("Enter");

  const approvals = page.getByTestId("approvals");
  const card = approvals.getByRole("group", { name: "Write NOTES.md" });
  await expect(card).toBeVisible();
  await page.keyboard.press("Alt+Shift+A");
  await expect(card).toBeFocused();
  // Its setup's output can arrive meanwhile and restart the wait before Y
  // counts: go to the card and press Y again until it is answered.
  await expect(async () => {
    await page.keyboard.press("Alt+Shift+A");
    await arm(page);
    await page.keyboard.press("y");
    await expect(approvals).toContainText("Nothing waits for your approval.", { timeout: 200 });
  }).toPass({ intervals: [0] });
  // It wrote its own copy, not the project's folder.
  expect(readIfThere(join(dir, "NOTES.md"))).toBeNull();

  await page.keyboard.press("Alt+Shift+R");
  const inbox = page.getByTestId("inbox");
  await expect(inbox.getByRole("navigation", { name: "Review items" }).getByRole("button")).toHaveCount(1);
  // Focus goes into Reviews: on its heading, or on the item when it was already listed.
  await expect.poll(() => inbox.evaluate((box) => box.contains(document.activeElement))).toBe(true);
  const item = inbox.getByTestId("inbox-item");
  await expect(item.getByTestId("inbox-diff")).toContainText("Notes from a worker.");
  // "Explain": a read-only agent's plain words, above the file's diff.
  await tabTo(page, item.getByTestId("inbox-explain"));
  await page.keyboard.press("Enter");
  await expect(item.getByTestId("inbox-file-explained")).toHaveText("Adds a line about the agent's work.");
  await expectAccessible(page, "in Reviews with an item and its explanation open");
  // "Second opinion": another agent reads the worker's copy and lists problems; sending one is the person's press.
  await tabTo(page, item.getByTestId("inbox-second-opinion"));
  await page.keyboard.press("Enter");
  const opinion = item.getByTestId("inbox-opinion");
  await expect(opinion).toContainText("The note does not say which worker wrote it.");
  await opinion.getByTestId("inbox-opinion-send").click();
  await expect(item.getByRole("textbox", { name: "Comment" })).toHaveValue(
    "A second opinion found this in NOTES.md:1: The note does not say which worker wrote it.",
  );
  await item.getByRole("textbox", { name: "Comment" }).fill("");
  // Keep sits in the bar under the explanation and the files, and Enter presses it.
  const keep = item.getByRole("button", { name: "Keep changes" });
  await tabTo(page, keep);
  // The item can reload as the agent's turn ends; Keep waits for that, as a person would.
  await expect(keep).toHaveAttribute("aria-disabled", "false");
  await page.keyboard.press("Enter");
  await expect.poll(() => readIfThere(join(dir, "NOTES.md"))).toBe("Notes from a worker.\n");
});

// The daemon's fake forge has the project's own branches on `origin`, and
// gives each pull request three checks: build passed, test failed, lint runs.
test("a worker's changes open as a draft pull request whose checks show on the item", async ({ page }) => {
  await openGitProject(page, "ovra-agents-pr-");
  await page.getByRole("textbox", { name: "Describe a task" }).fill("Write the notes");
  // One worker on its own copy is enough: a task's several workers are in the test above.
  await page.getByTestId("agent-mode").click();
  await page.getByRole("menuitemradio", { name: /^Separate copy/ }).click();
  await page.getByRole("button", { name: "Start", exact: true }).click();
  const approvals = page.getByTestId("approvals");
  await clickWhenArmed(
    page,
    approvals.getByRole("group", { name: "Write NOTES.md" }).getByRole("button", { name: "Allow" }),
  );
  await expect(approvals).toContainText("Nothing waits for your approval.");

  await page.keyboard.press("Alt+Shift+R");
  const inbox = page.getByTestId("inbox");
  const item = inbox.getByTestId("inbox-item");
  await expect(item.locator(".summary")).toHaveText("Wrote NOTES.md.");
  await item.getByRole("button", { name: "More choices" }).click();
  await item.getByRole("button", { name: "Open pull request…" }).click();

  const dialog = page.getByRole("dialog", { name: "Open pull request" });
  await expect(dialog.getByRole("list", { name: "Files in the pull request" })).toContainText("NOTES.md");
  await expect(dialog.getByTestId("pr-where")).toContainText("Signed in as octo on github.com");
  await expect(dialog.getByRole("textbox", { name: "Base branch" })).toHaveValue("main");
  await expect(dialog.getByRole("textbox", { name: "Title" })).toHaveValue("Wrote NOTES.md.");
  await expect(dialog.getByRole("checkbox", { name: "Draft" })).toBeChecked();
  await dialog.getByRole("textbox", { name: "Title" }).fill("Add the notes");
  await dialog.getByRole("button", { name: "Create pull request" }).click();
  await expect(dialog).toBeHidden();

  await expect(item.getByTestId("pr-chip")).toHaveText(/^PR #\d+ · draft · 1 of 3 checks passed$/);
  await expect(item.locator(".state").first()).toHaveText("Pull request opened");
  const checks = item.getByRole("list", { name: "Checks" });
  await expect(checks.getByRole("listitem")).toHaveText([/Passed\s*build/, /Failed\s*test/, /Running\s*lint/]);
  await expect(checks.getByRole("button", { name: "Send the log of test to the agent" })).toBeVisible();
  // Keep and Discard stay for work that should land locally too.
  await expect(item.getByRole("button", { name: "Keep changes", exact: true })).toBeVisible();
});

test("a direct session's protected files and git hooks need a look before approve", async ({ page }) => {
  const dir = await openGitProject(page, "ovra-agents-protected-");
  await page.getByRole("textbox", { name: "Describe a task" }).fill("Fix the typo");
  await page.getByRole("button", { name: "Start", exact: true }).click();
  const approvals = page.getByTestId("approvals");
  for (const name of ["Run ls -la", "Edit README.md"]) {
    const card = approvals.getByRole("group", { name });
    await expect(card).toBeVisible();
    await arm(page);
    const deny = card.getByRole("button", { name: "Deny", exact: true });
    await expect(deny).toHaveAttribute("aria-disabled", "false");
    await deny.click();
  }
  await expect(page.getByTestId("agent-session").getByRole("status")).toHaveText("Done");

  // Not the agent's file tools: the person (here the test) writes these.
  writeFileSync(join(dir, ".envrc"), "echo hi\n");
  writeFileSync(join(dir, ".mcp.json"), "{}\n");
  writeFileSync(join(dir, ".git/hooks/pre-commit"), "#!/bin/sh\n");

  await page.keyboard.press("Alt+Shift+R");
  const inbox = page.getByTestId("inbox");
  const entry = inbox.getByRole("navigation", { name: "Review items" }).getByRole("button");
  await expect(entry).toHaveCount(1);
  await expect(entry.getByTestId("item-protected")).toHaveText("2 files can run code or change agent rules");
  await expect(entry.getByTestId("item-git")).toHaveText("1 git hook changed");
  await entry.click();
  const item = inbox.getByTestId("inbox-item");
  await expect(item.getByTestId("inbox-git")).toContainText("pre-commit (added)");
  await expect(item.getByTestId("inbox-git")).toContainText("Git hooks run programs");
  await expect(item.getByTestId("inbox-protected")).toContainText("Discard leaves .envrc, .mcp.json as they are");
  await expect(item.getByTestId("inbox-protected")).not.toContainText("Discard restores");

  // It opens on the first protected file; Keep changes waits for the other one.
  const approve = item.getByRole("button", { name: "Keep changes", exact: true });
  await expect(item.getByTestId("inbox-diff")).toContainText("echo hi");
  await expect(item.getByTestId("inbox-protected-why")).toContainText(".mcp.json");
  await expect(approve).toHaveAttribute("aria-disabled", "true");
  await item
    .getByRole("list", { name: "Changed files" })
    .getByRole("button", { name: /\.mcp\.json/ })
    .click();
  await expect(item.getByTestId("inbox-protected-why")).toBeHidden();
  await expect(approve).toHaveAttribute("aria-disabled", "false");
  await approve.click();
  await expect(item).toContainText("Kept");
  expect(existsSync(join(dir, ".envrc"))).toBe(true);
  expect(existsSync(join(dir, ".git/hooks/pre-commit"))).toBe(true);
});

test("a research agent changes nothing, its report is saved as a doc, and a schedule runs one", async ({ page }) => {
  const dir = await openGitProject(page, "ovra-agents-research-");
  await page.getByTestId("agent-mode").click();
  await page.getByRole("menuitemradio", { name: /^Research/ }).click();
  await page.getByRole("textbox", { name: "Describe a task" }).fill("How does the readme read?");
  await page.getByRole("button", { name: "Start", exact: true }).click();
  // The fake agent asks to run `ls -la` and edit README.md: research refuses
  // both without asking, so nothing waits for an answer.
  const save = page.getByRole("button", { name: "Save as doc" });
  await expect(save).toBeVisible();
  await save.click();
  const day = new Date().toISOString().slice(0, 10);
  const path = `docs/research/${day}-how-does-the-readme-read.md`;
  await expect(page.getByTestId("agent-report")).toContainText(`Saved as ${path}`);
  expect(readIfThere(join(dir, path))).toContain("# How does the readme read?");
  expect(readFileSync(join(dir, "README.md"), "utf8")).toBe("teh readme\n");

  // A schedule, once switched on in Settings, runs the same kind of agent.
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  const panes = settings.getByRole("navigation", { name: "Settings panes" });
  await panes.getByRole("button", { name: "Agents" }).click();
  // Schedules are an extra feature, folded away until asked for.
  await settings.getByText("Extra features", { exact: true }).click();
  // Off by default, and no Schedules pane until it is on.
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
    await pane.getByLabel("Time").fill(`${hour}:00`);
    await pane.getByRole("button", { name: "Add schedule" }).click();
    const row = pane.getByTestId("schedule-row");
    await expect(row).toContainText("Every day at");
    await expect(row.getByTestId("schedule-next")).toContainText("Next run");
    await row.getByRole("button", { name: "Run now" }).click();
    await expect(row.getByTestId("schedule-last")).toContainText("Last run started");
    await page.keyboard.press("ControlOrMeta+Comma");
    // The research report is still open: back to the list of tasks.
    await page.getByTestId("agents").getByRole("button", { name: "All tasks" }).click();
    await expect(page.getByTestId("agents").getByText("Scheduled · Nightly check")).toBeVisible();
  } finally {
    // The daemon is shared: other tests see Settings as they expect.
    await page.keyboard.press("ControlOrMeta+Comma");
    await panes.getByRole("button", { name: "Agents" }).click();
    await settings.getByTestId("schedules-switch").uncheck();
  }
});

test("go back to a message: its file is gone, the message is back in the box, undo brings it back, and the task undoes as a whole", async ({
  page,
}) => {
  // Tasks that start with "Checkpoint" write one.txt, then two.txt on the reply.
  const dir = await openGitProject(page, "ovra-agents-checkpoints-");
  const approvals = page.getByTestId("approvals");
  const allow = async (name: string) => {
    const card = approvals.getByRole("group", { name });
    await expect(card).toBeVisible();
    await arm(page);
    const yes = card.getByRole("button", { name: "Allow" });
    await expect(yes).toHaveAttribute("aria-disabled", "false");
    await yes.click();
  };
  const session = page.getByTestId("agent-session");
  await page.getByRole("textbox", { name: "Describe a task" }).fill("Checkpoint: write one");
  await page.getByRole("button", { name: "Start", exact: true }).click();
  await allow("Write one.txt");
  await expect(session.getByTestId("transcript").getByText("Wrote one.txt.", { exact: true })).toBeVisible();
  const reply = page.getByRole("textbox", { name: "Reply", exact: true });
  await reply.fill("Now write two");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await allow("Write two.txt");
  await expect(session.getByTestId("transcript").getByText("Wrote two.txt.", { exact: true })).toBeVisible();
  await expect(session.getByRole("status")).toHaveText("Done");
  expect(readIfThere(join(dir, "two.txt"))).toBe("two.txt from the agent\n");

  // From the keyboard: the quiet action shows on focus.
  const back = session.getByRole("button", { name: "Go back to here" });
  await expect(back).toHaveCount(2);
  await back.nth(1).focus();
  // It asks nothing: Undo go back takes it back.
  await page.keyboard.press("Enter");
  const result = session.getByTestId("go-back-result");
  await expect(result).toContainText("Set back: two.txt.");
  expect(readIfThere(join(dir, "two.txt"))).toBeNull();
  expect(readIfThere(join(dir, "one.txt"))).toBe("one.txt from the agent\n");
  await expect(reply).toHaveValue("Now write two");
  await expect(session.getByTestId("set-back-divider")).toBeVisible();

  await result.getByRole("button", { name: "Undo go back" }).click();
  await expect(result).toContainText("Put back: two.txt.");
  expect(readIfThere(join(dir, "two.txt"))).toBe("two.txt from the agent\n");
  await expect(session.getByTestId("set-back-divider")).toBeHidden();

  // The whole task, from its summary card: undone in one press, and put back.
  const decision = session.getByTestId("task-decision");
  await expect(decision).toContainText("2 files · +2 −0 · in your folder");
  await decision.getByRole("button", { name: "Undo these changes" }).click();
  const undone = session.getByTestId("after-undo");
  await expect(undone).toContainText("Undone. The files are back as they were before the task.");
  expect([readIfThere(join(dir, "one.txt")), readIfThere(join(dir, "two.txt"))]).toEqual([null, null]);
  await undone.getByRole("button", { name: "Put the changes back" }).click();
  await expect(decision).toBeVisible();
  expect(readIfThere(join(dir, "one.txt"))).toBe("one.txt from the agent\n");
});

test("a task in this folder's part is undone in the editor, from the line above it", async ({ page }) => {
  // The "Checkpoint" agent writes one.txt over what is there.
  const dir = await openGitProject(page, "ovra-agents-parts-", { "one.txt": "first\nsecond\n" });
  await page.getByRole("textbox", { name: "Describe a task" }).fill("Checkpoint: write one");
  await page.getByRole("button", { name: "Start", exact: true }).click();
  const card = page.getByTestId("approvals").getByRole("group", { name: "Write one.txt" });
  await expect(card).toBeVisible();
  await arm(page);
  await card.getByRole("button", { name: "Allow" }).click();
  await expect(page.getByTestId("task-decision")).toBeVisible();

  await page.getByRole("button", { name: "Code", exact: true }).click();
  await page.getByRole("treeitem", { name: /one\.txt/ }).click();
  await page.keyboard.press("ControlOrMeta+Alt+E");
  const part = page.getByTestId("main").getByTestId("agent-part");
  await expect(part).toHaveAttribute("aria-label", "Claude: 1 line added, 2 lines removed");
  await part.getByRole("button", { name: /^Undo this part/ }).click();
  await expect(part).toHaveCount(0);
  await expect.poll(() => readIfThere(join(dir, "one.txt"))).toBe("first\nsecond\n");
  await expect(page.getByTestId("main").locator(".cm-line").first()).toHaveText("first");
});

// Worktree setup (docs/specs/worktree-setup.md): the fake dev servers run a
// setup step named `fail` as a failure, so each worker stays preparing with
// the failed step until the person starts it anyway.
test("a worker is prepared, its setup fails, and Start anyway starts it", async ({ page }) => {
  const setup = { setup: [{ command: ["pnpm", "install"] }, { command: ["fail"] }] };
  await openGitProject(page, "ovra-agents-setup-", { ".ovra/worktree.json": JSON.stringify(setup) });
  await page.getByRole("textbox", { name: "Describe a task" }).fill("Write the notes");
  await page.getByTestId("agent-mode").click();
  await page.getByRole("menuitemradio", { name: /^Split into parts/ }).click();
  await page.getByRole("button", { name: "Start", exact: true }).click();

  // The task opens on its conversation; its workers are in the list.
  const agents = page.getByTestId("agents");
  await agents.getByRole("button", { name: "All tasks" }).click();
  // The worker's row, not the task's, whose summary can name the docs too.
  const docs = agents.getByRole("button", { name: /^docs · / });
  await expect(docs.locator(".state")).toHaveText("Setup failed at 2 of 2: fail");
  const prepared = agents.getByTestId("worker-setup").first();
  await expect(prepared.getByTestId("worker-setup-failed")).toHaveText("Step 2 of 2: fail exited with code 1");
  await prepared.getByRole("button", { name: "Show output" }).click();
  await expect(prepared.getByTestId("worker-setup-log")).toHaveText("fake fail");
  await expect(prepared.getByRole("button", { name: "Retry" })).toBeVisible();

  await prepared.getByRole("button", { name: "Start anyway" }).click();
  await expect(agents.getByTestId("worker-setup")).toHaveCount(2);
  // The worker's agent starts in its worktree and asks to write its notes.
  const card = page.getByTestId("approvals").getByRole("group", { name: "Write NOTES.md" });
  await expect(card).toBeVisible();
  await arm(page);
  await card.getByRole("button", { name: "Allow" }).click();
  await expect(docs.locator(".state")).not.toHaveText(/Setup failed/);

  // Stopping the task stops the workers still waiting on their setup.
  await agents.locator(".row-button", { hasText: "Write the notes" }).first().click();
  await page.getByTestId("agent-session").getByRole("button", { name: "End task" }).click();
  await agents.getByRole("button", { name: "All tasks" }).click();
  await expect(docs).toBeVisible();
  await expect(agents.getByTestId("worker-setup")).toHaveCount(0);
});

test("an agent's answer ends with a three-line summary, and History finds the task from another project to continue it", async ({
  page,
}) => {
  await openProject(page, "ovra-agents-history-a-");
  const word = `zebra${Date.now()}`;
  const agents = page.getByTestId("agents-panel");
  await page.getByRole("textbox", { name: "Describe a task" }).fill(`Write a README.md about ${word}`);
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(agents.getByRole("definition")).toHaveText(["wrote README.md", "every command in it ran", "Nothing"]);

  // Another project is open now; History still has the task.
  const other = mkdtempSync(join(tmpdir(), "ovra-agents-history-b-"));
  const id = await addProject(process.env.OVRA_URL ?? "", other);
  await page.evaluate((project) => localStorage.setItem("ovra.project", project), id);
  await page.reload();
  await expect(page.getByRole("button", { name: `Project ${basename(other)}, switch project` })).toBeVisible();
  await agents.getByTestId("agents-history").click();
  const history = page.getByTestId("history");
  await history.getByTestId("history-search").fill(word.toUpperCase());
  const row = history.getByTestId("history-row");
  await expect(row).toHaveCount(1);
  await expect(row).toContainText(`Write a README.md about ${word}`);
  await row.click();

  await expect(history).toBeHidden();
  await expect(agents.getByTestId("agent-session")).toContainText(`Write a README.md about ${word}`);
  await expect(agents.getByRole("definition")).toHaveText(["wrote README.md", "every command in it ran", "Nothing"]);
});
