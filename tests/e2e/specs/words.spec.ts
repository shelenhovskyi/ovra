import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { levelLine } from "../../../ui/src/access/words";
import type { AccessLevel } from "../../../ui/src/lib/protocol";
import { expect, loadProject, openSide, test } from "../test";

// How much the screens say, and whether they say it in the glossary's words
// (docs/glossary.md, "Words in the UI"). Each budget is the most words a
// screen may show; cutting copy lowers it here, adding copy needs a reason.
// Only the regions a test owns are counted: approvals and toasts of other
// tests' agents reach every page of the shared daemon.
// Set 2026-11-29 a little above what each screen said after the copy cut
// (12, 100, 59, 23 words; before it 26, 190, 126, 23). Safety, new on
// 2026-11-29, said 47; Rules lost its switch to it (44). Safety gained a
// Folders row on 2026-12-01 (folders outside the project, 51). The new
// window's pages, set 2026-12-02 a little above what they said: the
// Coordinator page with its greeting and the list said 83; Access, which
// took over Safety's levels with a line each, said 307 and, with Folders and
// what always asks folded and More's rows down to their names, 76.
// Counts are as on a computer with a sandbox (CI's): lines that only a
// computer without one shows, or that come when the setup check answers, are
// left out, so the same copy passes or fails everywhere (Coordinator 81,
// Access 78 on 2026-12-02). After the calm cleanup the same evening they
// said 35, 78, 69, 34 and 18. Access went to 77 on 2026-12-06 with a
// new level (Auto, ADR 0032) and the "Your environment" group. The
// Coordinator's setup page, new on 2026-12-06, said 74 empty; Agents at once
// moved there from Settings > Agents, which then said 59.
const BUDGET = {
  "coordinator page": 40,
  "coordinator setup": 80,
  "settings agents": 65,
  "settings access": 77,
  "settings rules": 40,
  "git panel": 20,
};

// Retired words still on these screens. Remove an entry once its screen
// says the glossary's word instead.
const NOT_YET: string[] = [];

/** The glossary's retired words: the backticked ones in the table's second column. */
function retired(): string[] {
  const glossary = readFileSync(join(import.meta.dirname, "../../../docs/glossary.md"), "utf8");
  const table = glossary.slice(glossary.indexOf("## Words in the UI"));
  return table
    .split("\n")
    .filter((line) => line.startsWith("| ") && !line.startsWith("| Say") && !line.startsWith("| ---"))
    .flatMap((line) => [...(line.split("|")[2] ?? "").matchAll(/`([^`]+)`/g)].map((m) => m[1] ?? ""));
}

const literal = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/**
 * Text on screen in `regions` (what a person reads: visible text, not
 * tooltips), and the text of the lines in them with a `besides` test id:
 * those show only on some computers (no sandbox here), some only once a check
 * answers, so both are read at the same moment and the lines left out of the count.
 */
async function words(regions: Locator[], besides: string[]): Promise<{ text: string; besides: string }> {
  const read = await Promise.all(
    regions.map((r) =>
      r.evaluate(
        (el, ids) => ({
          // biome-ignore lint/performance/useDomNodeTextContent: only what is rendered and visible counts.
          text: (el as HTMLElement).innerText,
          besides: ids
            .flatMap((id) => [...el.querySelectorAll<HTMLElement>(`[data-testid="${id}"]`)])
            // biome-ignore lint/performance/useDomNodeTextContent: the same rendered text as above.
            .map((line) => line.innerText)
            .join("\n"),
        }),
        besides,
      ),
    ),
  );
  return { text: read.map((r) => r.text).join("\n"), besides: read.map((r) => r.besides).join("\n") };
}

const wordCount = (text: string) => text.split(/\s+/).filter((w) => /[\p{L}\p{N}]/u.test(w)).length;

/**
 * The level lines in Settings > Access as a computer with a sandbox says
 * them: without one, some say more (Work alone runs only commands that read),
 * so the budget would hold on one computer and fail on another.
 */
function asWithSandbox(text: string): string {
  const levels: AccessLevel[] = ["ask_first", "edit_files", "work_alone", "full_access"];
  const none = { sandbox: false, computer: "this computer" };
  const sandbox = { sandbox: true, computer: "this computer" };
  return levels.reduce(
    (said, level) =>
      [false, true]
        .flatMap((counts) => [false, true].map((commands) => levelLine(level, none, counts, commands)))
        .reduce((t, line) => t.replace(line, levelLine(level, sandbox, true)), said),
    text,
  );
}

async function expectWords(name: keyof typeof BUDGET, regions: Locator[], besides: string[] = []): Promise<void> {
  const read = await words(regions, besides);
  const text = asWithSandbox(read.text);
  const count = wordCount(text) - wordCount(read.besides);
  const found = retired()
    .filter((word) => !NOT_YET.includes(word))
    .filter((word) => new RegExp(`(?<![\\p{L}\\p{N}])${literal(word)}(?![\\p{L}\\p{N}])`, "u").test(text));
  if (process.env.OVRA_WORDS_SHOW) console.log(`WORDS ${name}: ${count} ${JSON.stringify(found)}`);
  test.info().annotations.push({ type: "words", description: `${name}: ${count}` });
  expect(found, `retired words on ${name}`).toEqual([]);
  expect(count, `words on ${name}`).toBeLessThanOrEqual(BUDGET[name]);
}

/** Opens a new git repository with README.md committed; returns its folder. */
async function openProject(page: Page): Promise<string> {
  const url = process.env.OVRA_URL;
  if (!url) throw new Error("OVRA_URL is not set; the daemon fixture did not run");
  const dir = mkdtempSync(join(tmpdir(), "ovra-words-"));
  writeFileSync(join(dir, "README.md"), "readme\n");
  const run = (...args: string[]) => execFileSync("git", args, { cwd: dir });
  run("init", "-q", "-b", "main");
  run("add", "README.md");
  run("-c", "user.name=e2e", "-c", "user.email=e2e@example.invalid", "commit", "-q", "-m", "start");
  await loadProject(page, dir, url);
  await expect(page.getByTestId("project-name")).toBeVisible();
  return dir;
}

async function openSettings(page: Page, pane: string): Promise<Locator> {
  await page.getByTestId("open-settings").click();
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("navigation", { name: "Settings panes" }).getByRole("button", { name: pane }).click();
  const region = settings.getByRole("region", { name: pane });
  await expect(region).toBeVisible();
  return region;
}

// One test, so the page starts once: the Coordinator page, then the
// project's git panel in the side, then Settings over both.
test("the Coordinator page, the git panel and Settings > Agents, Access and Rules stay within their words", async ({
  page,
}) => {
  const dir = await openProject(page);
  const coordinator = page.getByRole("main", { name: "Coordinator" });
  await expect(coordinator.getByRole("textbox", { name: "Tell the Coordinator what to do" })).toBeVisible();
  await expect(
    coordinator.getByRole("log", { name: "Conversation with the Coordinator" }).getByRole("listitem"),
  ).toHaveCount(1);
  // The notes from the setup check depend on the computer and come when the check answers, any time after the page starts.
  await expectWords(
    "coordinator page",
    [coordinator, page.getByRole("navigation", { name: "Tasks" })],
    ["coordinator-setup", "coordinator-trust", "coordinator-api-key"],
  );
  await coordinator.getByTestId("coordinator-more").click();
  await page.getByRole("menuitem", { name: "Set up the Coordinator…" }).click();
  await expectWords("coordinator setup", [coordinator.getByTestId("setup-page")]);
  await coordinator.getByTestId("setup-back").click();

  // The git panel with one new file (README.md is committed).
  writeFileSync(join(dir, "notes.md"), "notes\n");
  const side = await openSide(page, { tab: "changes", width: "full" });
  const git = side.getByTestId("git");
  await expect(git.getByRole("button", { name: "notes.md , new file" })).toBeVisible();
  await expectWords("git panel", [git]);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");

  await expectWords("settings agents", [await openSettings(page, "Agents")]);
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("navigation", { name: "Settings panes" }).getByRole("button", { name: "Access" }).click();
  const access = settings.getByRole("region", { name: "Access" });
  await expect(access.getByTestId("access-open-rules")).toBeVisible();
  // Without a sandbox (a container, a Mac for now) Access says so in more lines, and offers its yeses.
  await expectWords("settings access", [access], ["access-sandbox", "access-no-sandbox"]);
  await access.getByTestId("access-open-rules").click();
  const rules = settings.getByRole("region", { name: "Rules" });
  await expect(rules).toBeVisible();
  await expectWords("settings rules", [rules]);
});
