import { copyFileSync, cpSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join, resolve } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { binary, root, startDaemon } from "../daemon";
import { expect, loadProject, test } from "../test";

// The real claude driver against `fake-claude`, which plays the recorded
// session (crates/agent-runtime/fixtures) whose prompt each test sends: the
// contract tests replay the same files. This file has its own daemon: the
// shared one runs the scripted fake agent instead.
test.describe.configure({ mode: "serial" });

/** Where each project keeps a copy of the recordings. fake-claude runs in
 * the sandbox, which hides the home folder (and so a checkout in it), but
 * shows the work dir: a relative fixture path is read from there. */
const fixtures = "fake-claude-fixtures";

let daemon: { url: string; stop: () => void } | undefined;

test.beforeAll(async () => {
  // Found first on PATH under the name Ovra looks for.
  const bin = mkdtempSync(join(tmpdir(), "ovra-fake-claude-"));
  copyFileSync(binary("fake-claude"), join(bin, process.platform === "win32" ? "claude.exe" : "claude"));
  daemon = await startDaemon([], {
    ...process.env,
    PATH: `${bin}${delimiter}${process.env.PATH ?? ""}`,
    OVRA_FAKE_CLAUDE_FIXTURE: fixtures,
  });
});

test.afterAll(() => daemon?.stop());

/** Approvals wait 500 ms before they can be answered, and their result line stands 600 ms; skip both waits. `head` is the request's kind, `what` its subject. */
async function allow(page: Page, head: string, what: RegExp): Promise<void> {
  const box = page.getByTestId("centre-dock").getByRole("group", { name: `Approval: ${head}` });
  await expect(box).toContainText(what);
  await page.clock.fastForward(600);
  const allow = box.getByRole("button", { name: /^Allow once/ });
  await allow.click();
  // And the result line's RESULT_MS once it stands, as clickWhenArmed's goOn does.
  await expect(allow).toBeHidden();
  await page.clock.fastForward(600);
}

/** Opens a new project with a README and starts Claude on `prompt`, in the folder, with no Coordinator. */
async function start(page: Page, prompt: string): Promise<Locator> {
  if (!daemon) throw new Error("the daemon did not start");
  const dir = mkdtempSync(join(tmpdir(), "ovra-driver-"));
  writeFileSync(join(dir, "README.md"), "# Demo\n\nThis is teh demo.\n");
  cpSync(resolve(root, "crates/agent-runtime/fixtures"), join(dir, fixtures), { recursive: true });
  await page.clock.install();
  await loadProject(page, dir, daemon.url);
  await expect(page.getByTestId("project-name")).toBeVisible();
  await page.getByRole("button", { name: /^How it runs/ }).click();
  await page.getByRole("menuitemradio", { name: /^In my folder/ }).click();
  // The recording's prompts, word for word: fake-claude checks every line.
  await page.getByRole("textbox", { name: "Tell the Coordinator what to do" }).fill(prompt);
  await page.keyboard.press("ControlOrMeta+Enter");
  await page
    .getByRole("navigation", { name: "Tasks" })
    .getByRole("button")
    .filter({ hasText: prompt.slice(0, 24) })
    .click();
  return page.getByRole("main", { name: "Task" });
}

/** Sends `text` to the agent from the task's own box. */
async function reply(task: Locator, text: string): Promise<void> {
  await task.getByRole("textbox", { name: "Message to Claude" }).fill(text);
  await task.getByRole("button", { name: "Send" }).click();
}

test("a recorded Claude session runs through the real driver", async ({ page }) => {
  const task = await start(
    page,
    "Fix the typo in README.md with the Edit tool. Do not run commands and do not change anything else.",
  );
  await allow(page, "Wants to change a file", /README\.md/);

  const transcript = task.getByTestId("transcript");
  await expect(transcript).toContainText(/I fixed the typo in `?README\.md`? line 3/);
  // A folder without git has no review: the task's own box takes the next turn.
  await reply(task, "Now run `echo ok > done.txt` with the Bash tool once, then say done.");
  await allow(page, "Wants to run a command", /echo ok > done\.txt/);
  await expect(transcript).toContainText(/Claude\s*Done\./);
  // A mismatch with the recording would have made fake-claude exit 2: the task would say Failed.
  await expect(task).not.toContainText("Failed");
});

test("an interrupted turn says the person stopped it, and the session goes on", async ({ page }) => {
  const task = await start(
    page,
    "Run the shell command `ping -c 120 127.0.0.1` with the Bash tool in the foreground (not in the background), then tell me its last line.",
  );
  await allow(page, "Wants to run a command", /ping -c 120 127\.0\.0\.1/);
  await task.getByTestId("task-stop").click();

  const transcript = task.getByTestId("transcript");
  // The interrupt goes through the recorded CLI's stdin and back: longer than one step under load.
  await expect(transcript).toContainText("You interrupted this turn.", { timeout: 6_000 });
  await expect(transcript.locator("li.error")).toHaveCount(0);
  await expect(transcript.getByRole("button", { name: "Retry" })).toHaveCount(0);

  await reply(task, "Never mind. Reply with just the word: ready");
  await expect(transcript).toContainText(/Claude\s*ready/);
  await expect(task).not.toContainText("Failed");
});
