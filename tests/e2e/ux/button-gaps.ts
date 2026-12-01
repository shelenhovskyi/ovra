// Finds capsule buttons that sit closer than --sp-2 (8 px) to the next button
// in their row, screen by screen, in both themes and a narrow window:
//
//   just ux tests/e2e/ux/button-gaps.ts --seed small
//
// The owner's Mac screenshot (2026-12-01) showed Stop and End task almost
// touching. Findings go to <out>/findings.json and the session log; a
// segmented control (buttons that share one track) is meant to touch and is
// left out.

import { writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import type { Session } from "./run.ts";

type Finding = { screen: string; pair: string; gap: number };
type Page = Session["page"];

async function audit(page: Page, out: string, screen: string, found: Finding[]): Promise<void> {
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(150);
  await page.screenshot({ path: join(out, `${screen}.png`) });
  const list = await page.evaluate(() => {
    const capsule = (el: Element): boolean => {
      const r = el.getBoundingClientRect();
      const cs = getComputedStyle(el);
      if (r.width === 0 || r.height === 0 || cs.visibility === "hidden") return false;
      const filled = cs.backgroundColor !== "rgba(0, 0, 0, 0)" && cs.backgroundColor !== "transparent";
      const lined = cs.borderTopStyle !== "none" && Number.parseFloat(cs.borderTopWidth) > 0;
      return el.classList.contains("btn") || filled || lined;
    };
    const name = (el: Element): string =>
      (el.getAttribute("aria-label") ?? el.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, 30);
    const buttons = [...document.querySelectorAll("button, a.btn, [role=button]")].filter(capsule);
    const out: { pair: string; gap: number }[] = [];
    for (const a of buttons) {
      const ra = a.getBoundingClientRect();
      let best: { el: Element; gap: number } | undefined;
      for (const b of buttons) {
        if (a === b || a.contains(b) || b.contains(a)) continue;
        const rb = b.getBoundingClientRect();
        const overlap = Math.min(ra.bottom, rb.bottom) - Math.max(ra.top, rb.top);
        if (overlap < Math.min(ra.height, rb.height) / 2) continue;
        const gap = rb.left - ra.right;
        if (gap < -0.5 || (best && gap >= best.gap)) continue;
        best = { el: b, gap };
      }
      if (!best || best.gap >= 7.5) continue;
      // Segmented controls share a track on purpose.
      if (
        a.closest("[role=radiogroup], [role=tablist], .segmented") ===
          best.el.closest("[role=radiogroup], [role=tablist], .segmented") &&
        a.closest("[role=radiogroup], [role=tablist], .segmented")
      )
        continue;
      out.push({ pair: `${name(a)} | ${name(best.el)}`, gap: Math.round(best.gap * 10) / 10 });
    }
    return out;
  });
  for (const f of list) found.push({ screen, ...f });
}

async function walk(
  session: Session,
  scheme: "dark" | "light",
  width: number,
  found: Finding[],
  out: string,
): Promise<void> {
  const context = await session.browser.newContext({ viewport: { width, height: 800 }, colorScheme: scheme });
  const page = await context.newPage();
  const tag = `${scheme}-${width}`;
  await page.goto(session.url);
  await page
    .getByTestId("status")
    .filter({ hasText: /^Connected/ })
    .waitFor();
  await audit(page, out, `${tag}-01-start`, found);
  await page.getByTestId("project-list").getByRole("button").filter({ hasText: "demo-app" }).first().click();
  await page.getByRole("textbox", { name: "Describe a task" }).waitFor();
  await audit(page, out, `${tag}-02-workspace`, found);

  // A task that keeps working: Stop, End task (the owner's screenshot).
  const field = page.getByRole("textbox", { name: "Describe a task" });
  await field.fill("Stream the notes");
  await page.keyboard.press("ControlOrMeta+Enter");
  await page.getByTestId("agent-session").getByRole("button", { name: "Stop", exact: true }).waitFor();
  await audit(page, out, `${tag}-03-task-working`, found);
  const task = page.getByTestId("agent-session");
  await task.getByRole("button", { name: "Stop", exact: true }).click();
  await task.getByRole("button", { name: /^Archive / }).waitFor();
  await audit(page, out, `${tag}-04-task-done`, found);

  // Archiving frees the folder for the next task (it may ask first).
  await task.getByRole("button", { name: /^Archive / }).click();
  const confirm = page.getByTestId("agents-close-confirm");
  if (await confirm.isVisible().catch(() => false)) {
    await audit(page, out, `${tag}-05-archive-confirm`, found);
    await confirm.getByRole("button", { name: "Archive", exact: true }).click();
  }

  // An approval card.
  await field.fill("Fix the typo");
  await page.keyboard.press("ControlOrMeta+Enter");
  await page.getByTestId("approvals").locator("[data-request]").first().waitFor();
  await page.waitForTimeout(700);
  await audit(page, out, `${tag}-06-approval`, found);

  // Reviews.
  await page.keyboard.press("Alt+Shift+R");
  await page.waitForTimeout(300);
  await audit(page, out, `${tag}-07-reviews`, found);
  const first = page.getByTestId("inbox").getByRole("navigation", { name: "Review items" }).getByRole("button").first();
  if (await first.isVisible().catch(() => false)) {
    await first.click();
    await audit(page, out, `${tag}-08-review-item`, found);
    const discard = page.getByTestId("inbox-item").getByRole("button", { name: "Discard…" });
    if (await discard.isVisible().catch(() => false)) {
      await discard.click();
      await audit(page, out, `${tag}-09-discard-confirm`, found);
    }
  }
  await page.keyboard.press("Escape");

  for (const [key, screen] of [
    ["ControlOrMeta+Comma", "10-settings"],
    ["ControlOrMeta+Shift+KeyF", "11-search"],
  ] as const) {
    await page.keyboard.press(key);
    await page.waitForTimeout(300);
    await audit(page, out, `${tag}-${screen}`, found);
    await page.keyboard.press("Escape");
  }
  await context.close();
}

async function walkReviews(
  session: Session,
  scheme: "dark" | "light",
  width: number,
  found: Finding[],
  out: string,
): Promise<void> {
  const context = await session.browser.newContext({ viewport: { width, height: 800 }, colorScheme: scheme });
  const page = await context.newPage();
  const tag = `reviews-${scheme}-${width}`;
  await page.goto(session.url);
  await page.getByTestId("project-list").getByRole("button").filter({ hasText: "demo-app" }).first().click();
  await page.getByRole("textbox", { name: "Describe a task" }).fill("Write the notes");
  await page.getByTestId("agent-mode").click();
  await page.getByRole("menuitemradio", { name: /^Split into parts/ }).click();
  await page.getByRole("button", { name: "Start", exact: true }).click();
  const approvals = page.getByTestId("approvals");
  for (let allowed = 0; allowed < 3; allowed++) {
    const allow = approvals
      .getByRole("group", { name: "Write NOTES.md" })
      .first()
      .getByRole("button", { name: "Allow" });
    await allow.waitFor();
    if (allowed === 0) await audit(page, out, `${tag}-01-approval`, found);
    await page.waitForFunction((el) => el?.getAttribute("aria-disabled") === "false", await allow.elementHandle());
    await allow.click();
    await page.waitForTimeout(300);
  }
  await page.keyboard.press("Alt+Shift+R");
  const inbox = page.getByTestId("inbox");
  await inbox.getByRole("navigation", { name: "Review items" }).getByRole("button").first().click();
  await inbox.getByTestId("inbox-item").waitFor();
  await page.waitForTimeout(300);
  await audit(page, out, `${tag}-02-review-item`, found);
  await inbox.getByTestId("inbox-item").getByRole("button", { name: "Discard…" }).click();
  await page.waitForTimeout(200);
  await audit(page, out, `${tag}-03-discard-confirm`, found);
  await context.close();
}

export default async function buttonGaps(session: Session): Promise<void> {
  const out = dirname(await session.shot("00-blank"));
  const found: Finding[] = [];
  // One walk per run (the fixture folder is used up by a walk): GAPS=light:1280,
  // or GAPS=reviews:dark:1280 for a split task's Reviews.
  const parts = (process.env.GAPS ?? "dark:1280").split(":");
  const reviews = parts[0] === "reviews";
  const [scheme, width] = (reviews ? parts.slice(1) : parts) as ["dark" | "light", string];
  await (reviews ? walkReviews : walk)(session, scheme, Number(width), found, out);
  const file = join(out, "findings.json");
  writeFileSync(file, `${JSON.stringify(found, null, 2)}\n`);
  const pairs = new Map<string, string>();
  for (const f of found) if (!pairs.has(f.pair)) pairs.set(f.pair, `${f.gap} px (${f.screen})`);
  for (const [pair, where] of pairs) console.log(`${pair}: ${where}`);
  console.log(`findings: ${found.length} (${pairs.size} pairs) -> ${file}`);
}
