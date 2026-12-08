import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, stopAgents, test } from "../test";

// Questions that wait (docs/specs/deferred-questions.md). With --fake-agent a
// task that starts with "Questions" asks the person two questions on the board
// and keeps working; the Coordinator page lists them one row each, and Send
// answers both.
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
  // What waits keeps to the conversation's column, as its lines do.
  const edges = await coordinator.evaluate((main) => {
    const left = (sel: string) => main.querySelector(sel)?.getBoundingClientRect().left ?? -1;
    return [left("[data-testid=coordinator-waits]"), left(".talk p:not(.visually-hidden)")].map(Math.round);
  });
  expect(edges[0]).toBe(edges[1]);
  // When all that is new is what waits, the New line is its one hairline: no empty end of the talk, no second line.
  const gap = await coordinator.evaluate((main) => {
    const talk = main.querySelector(".talk") as HTMLElement;
    const line = document.createElement("li");
    line.className = "new-line";
    line.textContent = "New";
    talk.append(line);
    const waits = main.querySelector("[data-testid=coordinator-waits]") as HTMLElement;
    const text = waits.querySelector("p") as HTMLElement;
    const out = [
      getComputedStyle(waits).borderTopStyle,
      text.getBoundingClientRect().top - line.getBoundingClientRect().bottom,
    ];
    line.remove();
    return out;
  });
  expect(gap[0]).toBe("none");
  expect(gap[1]).toBeLessThan(24);
  await rows.first().click();
  await expect(questions.getByRole("radio", { name: /Redraw at @3x/ })).toContainText("needs the designer's files");
  await questions.getByRole("radio", { name: /Redraw at @3x/ }).click();
  await expect(rows.first()).toContainText("Redraw at @3x");
  // The questions are the conversation's last message: in a short window the open one scrolls with the talk, but Send stays whole in sight.
  await page.setViewportSize({ width: 1100, height: 560 });
  const send = questions.getByRole("button", { name: "Send 2 answers" });
  await expect(coordinator.locator(".dock [data-testid=coordinator-waits]")).toHaveCount(0);
  const cut = await send.evaluate((button) => {
    const body = button.closest<HTMLElement>("[data-testid=centre-body]");
    if (!body) return "no body";
    const [b, l] = [button.getBoundingClientRect(), body.getBoundingClientRect()];
    return b.top < l.top || b.bottom > l.bottom ? "cut" : "whole";
  });
  expect(cut).toBe("whole");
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
  await expect(box).toHaveValue("Questions about  Screenshot 10.33 ");
  await page.keyboard.press("ControlOrMeta+Enter");
  // The person's line keeps the pill, with the picture.
  const sent = coordinator.getByTestId("sent-pill");
  await expect(sent).toHaveText("Screenshot 10.33");
  await expect(sent.locator("img")).toHaveCount(1);

  const questions = coordinator.getByTestId("coordinator-questions");
  const rows = questions.locator("button[data-row]");
  await expect(rows).toHaveCount(2);
  await rows.first().click();
  const field = questions.getByRole("textbox", { name: "Answer in your words" });
  await field.fill("Like ");
  await field.press("End");
  await pasteScreenshot(page);
  await expect(field).toHaveValue(/^Like  Screenshot 10\.33/);
  await expect(questions.getByTestId("context-pills").locator(".pill img")).toHaveCount(1);
  // The field's own ground would hide the pill: the layer under it takes the ground.
  await expect(field).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
  // Dropped anywhere on the conversation, a file lands in the box; on the answer field, in the answer.
  expect(await dropScreenshot(coordinator.getByTestId("centre-body"))).toBe(true);
  await expect(box).toHaveValue(/Screenshot 12\.31/);
  await expect(field).not.toHaveValue(/12\.31/);
  expect(await dropScreenshot(field)).toBe(false);
  await expect(field).toHaveValue(/Screenshot 12\.31/);
  await questions.getByRole("button", { name: "Send 2 answers" }).click();
  await expect(questions).toHaveCount(0);
});
