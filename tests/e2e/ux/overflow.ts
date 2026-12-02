// What sticks out of its box in the new window: every menu, popover, dialog,
// Settings page, the composer and the side panel, opened one by one:
//
//   just ux tests/e2e/ux/overflow.ts
//
// Each screen is measured at 1100x700 and 1440x900 in dark and light with the
// checks of harsh-kit.ts (nothing spills out of its island or the window,
// nothing covers a control, cut text has an ellipsis) and of boxed.ts (no
// control reaches past the box drawn around it: a card, a warning panel, a
// menu, a field). The owner's Mac build of 2026-12-02 had a long confirm
// button out of the access menu's warning panel and out of the menu.
// Findings go to <out>/findings.json and the session log, screenshots to
// <out>/<size>-<theme>-<screen>.png. Not part of `just e2e` or its budget.

import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { controlsOutOfBox } from "../boxed.ts";
import { contentAtEdge, PADDED } from "../edges.ts";
import { call, type Finding, measure, report, until } from "./harsh-kit.ts";
import type { Session } from "./run.ts";

const SIZES = [
  { width: 1100, height: 700 },
  { width: 1440, height: 900 },
] as const;

const ISLANDS =
  "header.bar, .list.island, [data-testid=centre], aside[data-testid=side], [data-testid=side-over], [role=dialog], [role=menu], .popover";

type Started = { workers: { session: string }[] };

export default async function overflow(session: Session): Promise<void> {
  // A project whose name is as long as real ones get: buttons that name it are long too.
  const root = join(mkdtempSync(join(tmpdir(), "ovra-ux-")), "customer-portal-billing-template");
  mkdirSync(root);
  writeFileSync(join(root, "README.md"), "notes\n");
  const git = (...args: string[]) => execFileSync("git", args, { cwd: root });
  git("init", "-q", "-b", "main");
  git("add", ".");
  git("-c", "user.name=ux", "-c", "user.email=ux@example.invalid", "commit", "-q", "-m", "start");
  // A new file with long lines: its diff scrolls sideways.
  const long = (i: number) =>
    `// Line ${i}: ${"how long the music video's making went, in seconds, by stage; ".repeat(3)}`;
  writeFileSync(
    join(root, "VideoExportStagesWithAVeryLongName.swift"),
    `${Array.from({ length: 40 }, (_, i) => long(i)).join("\n")}\n`,
  );
  const project = ((await call(session.url, "projects.add", { root })) as { id: string }).id;
  // A task that keeps writing (its live line over the composer), and one that waits on a command.
  const stream = (await call(session.url, "orchestration.start", {
    project,
    prompt: "Stream the notes while reading the code",
    solo: true,
  })) as Started;
  await call(session.url, "orchestration.start", {
    project,
    prompt: "Harsh 1: check the release build sizes on every platform",
    solo: true,
  });
  await until("a waiting command", async () => {
    const pending = (await call(session.url, "permissions.pending")) as unknown[];
    return pending.length > 0 ? true : undefined;
  });
  session.note(`stream task ${stream.workers[0]?.session}`);
  const out = dirname(await session.shot("seeded"));
  const found: Finding[] = [];

  for (const scheme of ["dark", "light"] as const) {
    for (const size of SIZES) {
      const context = await session.browser.newContext({ viewport: size, colorScheme: scheme });
      await context.addInitScript((id) => localStorage.setItem("ovra.project", id), project);
      const page = await context.newPage();
      page.on("pageerror", (e) => found.push({ screen: "page", check: "page-error", what: e.message }));
      const tag = `${size.width}-${scheme}`;
      const screen = async (label: string): Promise<void> => {
        await page.waitForTimeout(300);
        await page.mouse.move(size.width - 2, size.height - 2);
        await page.screenshot({ path: join(out, `${tag}-${label}.png`) });
        for (const f of await measure(page, ISLANDS)) found.push({ screen: `${tag}-${label}`, ...f });
        for (const o of await page.evaluate(controlsOutOfBox, null))
          found.push({
            screen: `${tag}-${label}`,
            check: "out-of-box",
            what: `${o.control} out of ${o.box} by ${o.by}px`,
          });
        for (const e of await page.evaluate(contentAtEdge, PADDED))
          found.push({ screen: `${tag}-${label}`, check: "at-edge", what: `${e.what} ${e.gap}px from ${e.island}` });
      };
      const press = async (label: string, open: () => Promise<void>, then?: () => Promise<void>) => {
        try {
          await open();
          await screen(label);
          if (then) await then();
        } catch (err) {
          await page.screenshot({ path: join(out, `${tag}-${label}-failed.png`) });
          found.push({ screen: `${tag}-${label}`, check: "walk", what: String(err).split("\n").slice(0, 3).join(" ") });
        }
        await page.keyboard.press("Escape");
        await page.keyboard.press("Escape");
        await page.waitForTimeout(150);
      };
      const list = page.getByRole("navigation", { name: "Tasks" });
      const row = (text: string) => list.locator("[data-row]").filter({ hasText: text }).first();
      await page.goto(session.url);
      await row("Stream the notes").waitFor({ timeout: 20000 });
      await screen("coordinator");

      // The title bar's menus.
      const bar = page.getByTestId("top-bar");
      await press("project-menu", () => bar.getByTestId("project-name").click());
      await press("branch-menu", () => bar.getByTestId("top-branch").click());
      await press("needs", () => bar.getByTestId("needs-button").click());
      await press("search", () => bar.getByTestId("search-field").click());
      await press(
        "new-tasks-access",
        () => page.getByRole("main", { name: "Coordinator" }).getByTestId("new-tasks-access").click(),
        async () => {
          for (const level of ["full_access", "work_alone"]) {
            const button = page.getByTestId(`access-level-${level}`);
            if (!(await button.isVisible())) continue;
            await button.click();
            if (await page.getByTestId("access-risk").isVisible()) {
              await screen(`new-tasks-access-${level}`);
              await page.getByTestId("access-risk").getByRole("button", { name: "Cancel" }).click();
            }
          }
        },
      );
      await press("quick-box", () => page.keyboard.press("Alt+KeyN"));

      // A task that writes: its live line, the composer, its menus and the side.
      await row("Stream the notes").click();
      const centre = page.getByTestId("centre-place");
      await centre.getByTestId("task-live").waitFor({ timeout: 10000 });
      await screen("task-working");
      await press(
        "task-access",
        () => centre.getByTestId("task-access").click(),
        async () => {
          for (const level of ["full_access", "work_alone", "edit_files"]) {
            const button = page.getByTestId(`access-level-${level}`);
            if (!(await button.isVisible())) continue;
            await button.click();
            if (await page.getByTestId("access-risk").isVisible()) {
              await screen(`task-access-${level}`);
              await page.getByTestId("access-risk").getByRole("button", { name: "Cancel" }).click();
            }
          }
        },
      );
      await press("task-more", () => centre.getByRole("button", { name: /^More/ }).first().click());
      await press("composer-at", async () => {
        await centre.getByTestId("task-composer").locator("textarea").fill("@");
      });
      await centre.getByTestId("task-composer").locator("textarea").fill("");
      await page.getByTestId("centre-side").click();
      const side = page.getByTestId("side");
      await side.waitFor();
      for (const scope of ["Task's copy", "Your project"]) {
        await side.getByRole("radio", { name: scope }).click();
        for (const tab of await side.getByRole("tab").all()) {
          const name = ((await tab.textContent()) ?? "tab").trim().split(/\s/)[0]?.toLowerCase();
          await tab.click();
          await screen(`side-${scope.startsWith("Task") ? "task" : "project"}-${name}`);
        }
      }
      // The project's git diff of a new file with long lines, scrolled sideways: the line numbers stay.
      await side.getByRole("radio", { name: "Your project" }).click();
      await side.getByRole("tab", { name: /^Changes/ }).click();
      await press("git-diff", async () => {
        await page.getByTestId("side-code").getByText("Git", { exact: true }).first().click();
        await page.locator('[data-path$="LongName.swift"]:visible').first().click();
        await page
          .getByTestId("git-diff")
          .locator(".hunks")
          .evaluate((el) => {
            el.scrollLeft = 240;
          });
      });
      await page.getByRole("button", { name: "Hide the side" }).click();

      // A task waiting on a command: the approval box in the dock.
      await row("Harsh 1").click();
      await centre
        .getByRole("button", { name: /^Allow once/ })
        .first()
        .waitFor({ timeout: 10000 })
        .catch(() => {});
      await screen("approval");
      await press("approval-access", () => centre.getByTestId("change-access").click({ timeout: 2000 }));

      // Settings: every group page and every page behind its rows.
      await bar.getByTestId("open-settings").click();
      const settings = page.getByTestId("settings");
      await settings.waitFor();
      const panes = await settings
        .locator("nav [data-pane]")
        .evaluateAll((els) => els.map((el) => el.getAttribute("data-pane") ?? ""));
      for (const pane of panes) {
        await settings.locator(`nav [data-pane="${pane}"]`).click();
        await screen(`settings-${pane}`);
        const rows = await settings
          .locator(".pane [data-testid^='open-'], .pane [data-testid^='access-open-']")
          .evaluateAll((els) => els.map((el) => el.getAttribute("data-testid") ?? ""));
        for (const id of rows) {
          // Servers, Skills and the activity log are sheets over the window, not Settings pages.
          if (/(servers|skills|log)$/.test(id)) continue;
          await settings
            .getByTestId(id)
            .click()
            .catch(() => {});
          await screen(`settings-${pane}-${id.replace(/^(access-)?open-/, "")}`);
          await settings.locator(`nav [data-pane="${pane}"]`).click();
        }
      }
      await page.keyboard.press("Escape");
      await context.close();
    }
  }
  report(session, out, found);
}
