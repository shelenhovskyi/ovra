import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, stopAgents, test } from "../test";

// Questions that wait (docs/specs/deferred-questions.md). With --fake-agent a
// task that starts with "Questions" asks the person two questions on the board
// and keeps working; the Coordinator page lists them one row each in a card
// where they were asked, and Send answers both.
test.afterEach(({ page }) => stopAgents(page));

test("an agent's questions wait on the Coordinator page, one row each, and Send answers them", async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-questions-"));
  writeFileSync(join(dir, "README.md"), "app\n");
  const git = (...args: string[]) => execFileSync("git", args, { cwd: dir });
  git("init", "-q", "-b", "main");
  git("config", "user.name", "e2e");
  git("config", "user.email", "e2e@example.invalid");
  git("add", ".");
  git("commit", "-q", "-m", "start");
  await loadProject(page, dir);
  const coordinator = page.getByRole("main", { name: "Coordinator" });
  await page.getByRole("textbox", { name: "Tell the Coordinator what to do" }).fill("Questions about TestFlight");
  await page.keyboard.press("ControlOrMeta+Enter");

  const questions = coordinator.getByTestId("coordinator-questions");
  const rows = questions.locator("button[data-row]");
  await expect(rows).toHaveCount(2);
  await expect(rows.first()).toContainText("Switch to SF Symbols");
  // What waits is a card in the conversation where it was asked, never on the box; the first question is open.
  await expect(coordinator.locator(".talk [data-testid=coordinator-waits]")).toHaveCount(1);
  await expect(coordinator.locator(".dock [data-testid=coordinator-waits]")).toHaveCount(0);
  await expect(rows.first()).toHaveAttribute("aria-expanded", "true");
  await expect(questions.getByRole("radio", { name: /Redraw at @3x/ })).toContainText("needs the designer's files");
  await questions.getByRole("radio", { name: /Redraw at @3x/ }).click();
  await expect(rows.first()).toContainText("Redraw at @3x");
  // In a short window Send stays whole in sight, the box stays free.
  await page.setViewportSize({ width: 1100, height: 560 });
  const send = questions.getByRole("button", { name: "Send 2 answers" });
  await send.scrollIntoViewIfNeeded();
  await expect(send).toBeInViewport({ ratio: 1 });
  // The Send row wears the card's colour: one warm surface, no strip of the page's own under the button.
  const look = (el: Element) => `${getComputedStyle(el).backgroundColor} ${getComputedStyle(el).backgroundImage}`;
  expect(await send.locator("..").evaluate(look)).toBe(
    await coordinator.getByTestId("coordinator-waits").evaluate(look),
  );
  await send.click();
  await expect(questions).toHaveCount(0);
});

/** Pastes a one-pixel PNG named like a macOS screenshot into the focused field. */
async function pasteScreenshot(page: import("@playwright/test").Page): Promise<void> {
  await page.evaluate(() => {
    const png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    const bytes = Uint8Array.from(atob(png), (c) => c.charCodeAt(0));
    const data = new DataTransfer();
    data.items.add(new File([bytes], "Screenshot 2026-12-04 at 10.33.36.png", { type: "image/png" }));
    document.activeElement?.dispatchEvent(
      new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }),
    );
  });
}

/** Drags a one-pixel PNG over `target` (overlay shown: true when the page lit up) and drops it there. */
async function dropScreenshot(target: import("@playwright/test").Locator): Promise<boolean> {
  return target.evaluate((el) => {
    const png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    const bytes = Uint8Array.from(atob(png), (c) => c.charCodeAt(0));
    const data = new DataTransfer();
    data.items.add(new File([bytes], "Screenshot 2026-12-08 at 12.31.29.png", { type: "image/png" }));
    const fire = (type: string) =>
      el.dispatchEvent(new DragEvent(type, { dataTransfer: data, bubbles: true, cancelable: true }));
    fire("dragenter");
    fire("dragover");
    const lit = document.querySelector("[data-drop-area][data-file-over]") !== null;
    fire("drop");
    return lit;
  });
}

test("a screenshot goes with a message to the Coordinator and with an answer, as a pill in the words", async ({
  page,
}) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-questions-shot-"));
  writeFileSync(join(dir, "README.md"), "app\n");
  const git = (...args: string[]) => execFileSync("git", args, { cwd: dir });
  git("init", "-q", "-b", "main");
  git("config", "user.name", "e2e");
  git("config", "user.email", "e2e@example.invalid");
  git("add", ".");
  git("commit", "-q", "-m", "start");
  await loadProject(page, dir);
  const coordinator = page.getByRole("main", { name: "Coordinator" });
  const box = page.getByRole("textbox", { name: "Tell the Coordinator what to do" });
  await box.fill("Questions about ");
  await box.press("End");
  await pasteScreenshot(page);
  await expect(box).toHaveValue("Questions about \u2003\u2060Screenshot\u00a010.33 ");
  await page.keyboard.press("ControlOrMeta+Enter");
  // The person's line keeps the pill, with the picture.
  const sent = coordinator.getByTestId("sent-pill");
  await expect(sent).toHaveText("Screenshot 10.33");
  await expect(sent.locator("img")).toHaveCount(1);

  const questions = coordinator.getByTestId("coordinator-questions");
  const rows = questions.locator("button[data-row]");
  await expect(rows).toHaveCount(2);
  // The first question is open at once.
  await expect(rows.first()).toHaveAttribute("aria-expanded", "true");
  const field = questions.getByRole("textbox", { name: "Answer in your words" });
  await field.fill("Like ");
  await field.press("End");
  await pasteScreenshot(page);
  await expect(field).toHaveValue(/^Like \u2003\u2060Screenshot\u00a010\.33/);
  await expect(questions.getByTestId("context-pills").locator(".pill img")).toHaveCount(1);
  // The field's own ground would hide the pill: the layer under it takes the ground.
  await expect(field).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
  // Words growing above the field (a longer question, Show all) move it: the layer follows,
  // never left behind as a dark strip over the options.
  const moved = await field.evaluate(async (box) => {
    const words = document.createElement("p");
    words.style.height = "80px";
    box.parentElement?.before(words);
    await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
    const layer = box.previousElementSibling;
    return Math.round((layer?.getBoundingClientRect().y ?? 0) - box.getBoundingClientRect().y);
  });
  expect(moved).toBe(0);
  // Dropped anywhere on the conversation, a file lands in the box; on the answer field, in the answer.
  expect(await dropScreenshot(coordinator.getByTestId("centre-body"))).toBe(true);
  await expect(box).toHaveValue(/Screenshot\u00a012\.31/);
  await expect(field).not.toHaveValue(/12\.31/);
  expect(await dropScreenshot(field)).toBe(false);
  await expect(field).toHaveValue(/Screenshot\u00a012\.31/);
  await questions.getByRole("button", { name: "Send 2 answers" }).click();
  await expect(questions).toHaveCount(0);
});

/** A git repository with README.md, opened as the project, and a task the Coordinator starts in it; its Task. */
async function startTodo(page: import("@playwright/test").Page, prefix: string) {
  const dir = mkdtempSync(join(tmpdir(), prefix));
  writeFileSync(join(dir, "README.md"), "app\n");
  const git = (...args: string[]) => execFileSync("git", args, { cwd: dir });
  git("init", "-q", "-b", "main");
  git("config", "user.name", "e2e");
  git("config", "user.email", "e2e@example.invalid");
  git("add", ".");
  git("commit", "-q", "-m", "start");
  await loadProject(page, dir);
  await page.getByRole("textbox", { name: "Tell the Coordinator what to do" }).fill("Todo check of bug 63964");
  await page.keyboard.press("ControlOrMeta+Enter");
  await page
    .getByRole("navigation", { name: "Tasks" })
    .getByRole("button", { name: /^Todo check/ })
    .click();
  return page.getByRole("main", { name: "Task" });
}

// A lead's report asks under Needs you; the core puts each item on the board.
// One asked in words waits on its card in the report; one with buttons is a
// card at the end of the conversation (owner, 2026-12-08: a press on one sent
// the answer twice, and the report then asked the same question again; an
// answer typed in the reply box left its card asking). With --fake-agent a
// task that starts with "Todo" reports one of each kind.
test("an answer on a report's question card goes once, shows once, and the report never asks it again", async ({
  page,
}) => {
  const task = await startTodo(page, "ovra-questions-todo-");
  const asks = task.getByTestId("task-ask");
  await expect(asks).toHaveCount(2);
  // A long option wraps inside its card, its lines from the left (owner, 2026-12-09: the
  // suggested one ran past the card's left edge on one line).
  const which = asks.filter({ hasText: "Which system" });
  const card = await which.boundingBox();
  const options = which.getByRole("button", { name: /^iOS/ });
  await expect(options).toHaveCount(2);
  for (const option of await options.all()) {
    const box = await option.boundingBox();
    expect(card && box).toBeTruthy();
    if (!card || !box) continue;
    expect(box.x).toBeGreaterThanOrEqual(card.x);
    expect(box.x + box.width).toBeLessThanOrEqual(card.x + card.width);
    expect(box.height, "a long option takes more lines").toBeGreaterThan(40);
    expect(await option.evaluate((el) => getComputedStyle(el).textAlign)).toBe("start");
  }
  // Each is asked once: the ones with buttons on their cards, not again in the report above.
  await expect(task.getByTestId("needs-card")).toHaveCount(1);
  await expect(task.getByTestId("needs-card")).toContainText("How should the cause be proven?");

  await asks.first().getByRole("button", { name: "Done" }).click();
  const answers = task.getByTestId("board-answer");
  await expect(answers).toHaveCount(1);
  await expect(answers).toContainText("Sign in to the dev account");
  await expect(task.getByTestId("agent-text").filter({ hasText: "Thanks: the check goes on." })).toHaveCount(1);
  // The step is gone; the question in words waits at the end now that a newer answer stands below the report.
  await expect(asks).toHaveCount(2);
  await expect(asks.filter({ hasText: "Sign in" })).toHaveCount(0);
  // The answered step never comes back as a card in the report.
  await expect(task.getByTestId("needs-card").filter({ hasText: "Sign in" })).toHaveCount(0);
  await expect(task.getByTestId("needs-answered")).toHaveCount(0);

  await asks.filter({ hasText: "Which system" }).getByRole("button", { name: "iOS 27.2" }).click();
  await expect(answers).toHaveCount(2);
  await expect(answers.nth(1)).toContainText("Which system should the next check run on?");
  await expect(task.getByTestId("agent-text").filter({ hasText: "Thanks again" })).toHaveCount(1);
  await expect(asks).toHaveCount(1);
  await expect(task.getByTestId("needs-card").filter({ hasText: /Sign in|Which system/ })).toHaveCount(0);
  // Two answers, two turns of the lead: none went to it twice, and none shows as the person's own message.
  await expect(task.locator("li.mine")).toHaveCount(1);
  await expect(task.getByTestId("agent-text").filter({ hasText: "A third answer." })).toHaveCount(0);
});

test("words typed in the reply box answer the report's card they were on, and it stops asking", async ({ page }) => {
  const task = await startTodo(page, "ovra-questions-words-");
  await expect(task.getByTestId("needs-card")).toHaveCount(1);
  const field = page.getByRole("textbox", { name: "Message to Claude" });
  await field.fill("Build it with Xcode 26");
  await field.press("Enter");
  const chip = task.getByTestId("needs-answered");
  await expect(chip).toContainText("How should the cause be proven?");
  await expect(chip).toContainText("Build it with Xcode 26");
  await expect(task.getByTestId("needs-card")).toHaveCount(0);
  await expect(task.getByTestId("agent-text").filter({ hasText: "Thanks: the check goes on." })).toHaveCount(1);
  // The lead went on: what it did not get an answer to, it asks again if it still needs it.
  await expect(task.getByTestId("task-ask")).toHaveCount(0);
  await expect(task.getByTestId("agent-text").filter({ hasText: "Thanks again" })).toHaveCount(0);
});

test("Skip takes a question that no longer matters off, with Undo, and its asker hears it was skipped", async ({
  page,
}) => {
  await page.clock.install();
  const task = await startTodo(page, "ovra-questions-skip-");
  const asks = task.getByTestId("task-ask");
  await expect(asks).toHaveCount(2);
  const which = asks.filter({ hasText: "Which system" });
  // Off at once, with Undo while it waits to go (round 13, 5A).
  await which.getByTestId("task-ask-skip").click();
  await expect(which).toHaveCount(0);
  await task.getByTestId("task-ask-unskip").click();
  await expect(which).toHaveCount(1);
  await which.getByTestId("task-ask-skip").click();
  await expect(which).toHaveCount(0);
  await page.clock.fastForward(10_000);
  // A quiet line, never an answer the person chose.
  await expect(task.getByTestId("board-answer")).toContainText("You skipped “Which system");
  await expect(task.getByTestId("agent-text").filter({ hasText: "Thanks: the check goes on." })).toHaveCount(1);
});

// Owner 2026-12-10: a task that waited on a question could not be archived, and its
// question card stayed on the Coordinator page. Archive from its row takes both away.
test("a task that asks the person archives from its row, and its questions leave with it", async ({ page }) => {
  const task = await startTodo(page, "ovra-questions-archive-");
  await expect(task.getByTestId("task-ask")).toHaveCount(2);
  const row = page.getByRole("navigation", { name: "Tasks" }).getByRole("button", { name: /^Todo check/ });
  await row.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Archive" }).click();
  await expect(row).toHaveCount(0);
  const coordinator = page.getByRole("main", { name: "Coordinator" });
  await expect(coordinator).toBeVisible();
  await expect(coordinator.getByTestId("coordinator-questions")).toHaveCount(0);
  await expect(page.getByRole("button", { name: /Needs you/ })).toHaveCount(0);
});
