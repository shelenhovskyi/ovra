import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Locator, Page } from "@playwright/test";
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
const BUDGET = {
  "coordinator page": 90,
  "settings agents": 110,
  "settings access": 80,
  "settings rules": 50,
  "git panel": 25,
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

/** Words on screen in `regions` (what a person reads: visible text, not tooltips). */
async function words(regions: Locator[]): Promise<string> {
  // biome-ignore lint/performance/useDomNodeTextContent: only what is rendered and visible counts.
  const texts = await Promise.all(regions.map((r) => r.innerText()));
  return texts.join("\n");
}

const wordCount = (text: string) => text.split(/\s+/).filter((w) => /[\p{L}\p{N}]/u.test(w)).length;

/** `besides`: lines that show only on some computers (no sandbox here), left out of the count. */
async function expectWords(name: keyof typeof BUDGET, regions: Locator[], besides: Locator[] = []): Promise<void> {
  const text = await words(regions);
  const shownBesides = [];
  for (const b of besides) if (await b.isVisible()) shownBesides.push(b);
  const count = wordCount(text) - wordCount(await words(shownBesides));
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
  await expectWords("coordinator page", [coordinator, page.getByRole("navigation", { name: "Tasks" })]);

  // The git panel with one new file (README.md is committed).
  writeFileSync(join(dir, "notes.md"), "notes\n");
  const side = await openSide(page, { tab: "files", width: "full" });
  await side.getByRole("tablist", { name: "Code panes" }).getByRole("tab", { name: "Git" }).click();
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
  await expectWords(
    "settings access",
    [access],
    [access.getByTestId("access-sandbox"), access.getByTestId("access-no-sandbox")],
  );
  await access.getByTestId("access-open-rules").click();
  const rules = settings.getByRole("region", { name: "Rules" });
  await expect(rules).toBeVisible();
  await expectWords("settings rules", [rules]);
});
