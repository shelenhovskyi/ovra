// What sticks out of its box in the new window: every menu, popover, dialog,
// Settings page, the composer and the side panel, opened one by one:
//
//   just ux tests/e2e/ux/overflow.ts
//
// Each screen is measured at every size in SIZES (the app's smallest window
// up to 1920, short and tall ones) in dark and light with the
// checks of harsh-kit.ts (nothing spills out of its island or the window,
// nothing covers a control, cut text has an ellipsis) and of boxed.ts (no
// control reaches past the box drawn around it: a card, a warning panel, a
// menu, a field). The owner's Mac build of 2026-12-02 had a long confirm
// button out of the access menu's warning panel and out of the menu.
// Findings go to <out>/findings.json and the session log, screenshots to
// <out>/<size>-<theme>-<screen>.png. Not part of `just e2e` or its budget.
// OVRA_UX_SIZES=1100x700,1440x900 narrows the walk to those sizes.

import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { controlsOutOfBox } from "../boxed.ts";
import { contentAtEdge, PADDED } from "../edges.ts";
import { shortScrollEnds } from "../scroll-end.ts";
import { call, type Finding, measure, report, until } from "./harsh-kit.ts";
import type { Session } from "./run.ts";

// 640x400 is the smallest window app/tauri.conf.json allows.
const SIZES = (process.env.OVRA_UX_SIZES ?? "640x400,900x600,1100x700,1280x600,1280x800,1440x900,1920x1080,1100x1200")
  .split(",")
  .map((s) => {
    const [width, height] = s.split("x").map(Number);
    return { width: width ?? 0, height: height ?? 0 };
  });

const ISLANDS =
  "header.bar, .list.island, [data-testid=centre], aside[data-testid=side], [data-testid=side-over], [role=dialog], [role=menu], .popover";

type Started = { workers: { session: string }[] };

type Page = Session["page"];

/** Measures one open screen; `screen` names it for the findings. */
export type OnScreen = (page: Page, screen: string) => Promise<Finding[]>;

/** Overflow's checks of one screen. */
const overflowChecks: OnScreen = async (page, screen) => {
  const found: Finding[] = [];
  for (const f of await measure(page, ISLANDS)) found.push({ screen, ...f });
  for (const o of await page.evaluate(controlsOutOfBox, null))
    found.push({ screen, check: "out-of-box", what: `${o.control} out of ${o.box} by ${o.by}px` });
  for (const e of await page.evaluate(contentAtEdge, PADDED))
    found.push({ screen, check: "at-edge", what: `${e.what} ${e.gap}px from ${e.island}` });
  for (const e of await page.evaluate(shortScrollEnds))
    found.push({ screen, check: "scroll-end", what: `${e.where}: ${e.room}px after ${e.last}, takes ${e.need}` });
  return found;
};

export default async function overflow(session: Session): Promise<void> {
  const { out, found } = await walkScreens(session, SIZES, overflowChecks);
  report(session, out, found);
}

/**
 * Opens every screen of the new window (menus, popovers, the task, the side's
 * tabs, the approval box, every Settings page) at each size in dark and light,
 * saves <out>/<size>-<theme>-<screen>.png and runs `check` on it.
 */
export async function walkScreens(
  session: Session,
  sizes: { width: number; height: number }[],
  check: OnScreen,
): Promise<{ out: string; found: Finding[] }> {
  // A project whose name is as long as real ones get: buttons that name it are long too.
  const root = join(mkdtempSync(join(tmpdir(), "ovra-ux-")), "customer-portal-billing-template");
  mkdirSync(root);
  writeFileSync(join(root, "README.md"), "notes\n");
  // A dev server: with the split task's agents, the project's Preview offers where it runs ("Run in").
  mkdirSync(join(root, ".ovra"));
  writeFileSync(
    join(root, ".ovra/servers.json"),
    JSON.stringify({ servers: [{ name: "web", command: ["ready"], port: 5173 }] }),
  );
  const git = (...args: string[]) => execFileSync("git", args, { cwd: root });
  git("init", "-q", "-b", "main");
  git("add", ".");
  git("-c", "user.name=ux", "-c", "user.email=ux@example.invalid", "commit", "-q", "-m", "start");
  // A remote one commit behind: the git panel shows its filled Upload button by the branch.
  const remote = `${root}-remote.git`;
  execFileSync("git", ["init", "-q", "--bare", remote]);
  git("remote", "add", "origin", remote);
  git("push", "-q", "-u", "origin", "main");
  // A new file with long lines: its diff scrolls sideways.
  const long = (i: number) =>
    `// Line ${i}: ${"how long the music video's making went, in seconds, by stage; ".repeat(3)}`;
  writeFileSync(
    join(root, "VideoExportStagesWithAVeryLongName.swift"),
    `${Array.from({ length: 40 }, (_, i) => long(i)).join("\n")}\n`,
  );
  const project = ((await call(session.url, "projects.add", { root })) as { id: string }).id;
  // The fake forge's remote stands where the project was at its first fetch: then one more commit.
  await call(session.url, "git.fetch", { project });
  writeFileSync(join(root, "NOTES.md"), "more notes\n");
  git("add", "NOTES.md");
  git("-c", "user.name=ux", "-c", "user.email=ux@example.invalid", "commit", "-q", "-m", "notes");
  // Two stopped tasks: they fold into "2 done" at the block's foot.
  for (const prompt of ["Tidy the old notes", "Rename the release folder"]) {
    const task = (await call(session.url, "orchestration.start", {
      project,
      prompt,
      solo: true,
      access: "ask_first",
    })) as { id: string };
    await call(session.url, "orchestration.stop", { task: task.id });
  }
  // A plan the Coordinator keeps (its Plan word and page): the fake answers a bracketed label with it.
  const history = async () =>
    (await call(session.url, "coordinator.history", { project })) as {
      entries: { kind: string }[];
      answering?: number[];
    };
  for (const label of ["PLAN goal: Ship the beta", "PLAN stop: Sign in", "PLAN stop: Billing", "PLAN done: Sign in"]) {
    await call(session.url, "coordinator.send", { project, text: `[${label}] go` });
    await until("the Coordinator's answer", async () =>
      ((await history()).answering ?? []).length === 0 ? true : undefined,
    );
  }
  // A Coordinator task split among agents: its agents hang under its row; once each is allowed and done,
  // they show as done agent rows.
  await call(session.url, "coordinator.send", { project, text: "Write the notes", access: "ask_first" });
  const parts = await until("the agents' requests", async () => {
    const pending = (await call(session.url, "permissions.pending")) as { id: string }[];
    return pending.length >= 3 ? pending : undefined;
  });
  for (const ask of parts) await call(session.url, "permissions.answer", { id: ask.id, decision: "allow" });
  // A task that keeps writing (its live line over the composer), and one that waits on a command.
  const stream = (await call(session.url, "orchestration.start", {
    project,
    prompt: "Stream the notes while reading the code",
    solo: true,
    access: "ask_first",
  })) as Started;
  await call(session.url, "orchestration.start", {
    project,
    prompt: "Harsh 1: check the release build sizes on every platform",
    solo: true,
    access: "ask_first",
  });
  await until("a waiting command", async () => {
    const pending = (await call(session.url, "permissions.pending")) as unknown[];
    return pending.length > 0 ? true : undefined;
  });
  session.note(`stream task ${stream.workers[0]?.session}`);
  const out = dirname(await session.shot("seeded"));
  const found: Finding[] = [];

  for (const scheme of ["dark", "light"] as const) {
    for (const size of sizes) {
      const context = await session.browser.newContext({ viewport: size, colorScheme: scheme });
      await context.addInitScript((id) => localStorage.setItem("ovra.project", id), project);
      const page = await context.newPage();
      page.on("pageerror", (e) => found.push({ screen: "page", check: "page-error", what: e.message }));
      const tag = `${size.width}x${size.height}-${scheme}`;
      const screen = async (label: string): Promise<void> => {
        await page.waitForTimeout(300);
        await page.mouse.move(size.width - 2, size.height - 2);
        await page.screenshot({ path: join(out, `${tag}-${label}.png`) });
        found.push(...(await check(page, `${tag}-${label}`)));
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
      // One size that cannot finish its walk still leaves the others to measure.
      try {
        const list = page.getByRole("navigation", { name: "Tasks" });
        const row = (text: string) => list.locator("[data-row]").filter({ hasText: text }).first();
        await page.goto(session.url);
        await row("Stream the notes").waitFor({ timeout: 20000 });
        await screen("coordinator");
        // The plan's page, from the Plan word in the Coordinator's header.
        await press("plan", async () => {
          await page.getByTestId("plan-open").click();
          await page.getByTestId("plan-view").waitFor({ timeout: 5000 });
        });
        // The "2 done" fold, open: its quiet rows.
        await press(
          "done-fold",
          async () => {
            await list.locator("[data-row^='done:']").first().click();
            await row("Tidy the old notes").waitFor({ timeout: 5000 });
          },
          async () => {
            await list.locator("[data-row^='done:']").first().click();
          },
        );

        // The title bar's menus.
        const bar = page.getByTestId("top-bar");
        await press("project-menu", () => bar.getByTestId("project-name").click());
        await press("branch-menu", () => bar.getByTestId("top-branch").click());
        await press("needs", () => bar.getByTestId("needs-button").click());
        await press("search", () => bar.getByTestId("search-field").click());
        await press(
          "new-tasks-access",
          async () => {
            await page.getByRole("main", { name: "Coordinator" }).getByTestId("coordinator-more").click();
            await page.getByRole("menuitem", { name: "Set up the Coordinator…" }).click();
            await page.getByTestId("setup-access").click();
          },
          async () => {
            for (const level of ["auto", "bypass"]) {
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
        // The project's Preview beside the Coordinator: its servers and where they run.
        await press(
          "project-preview",
          async () => {
            await page.keyboard.press("ControlOrMeta+Alt+KeyB");
            await page.getByTestId("side-tab-preview").click();
            await page.getByTestId("servers-work-dir").waitFor({ timeout: 5000 });
          },
          async () => {
            await page.getByTestId("servers-work-dir").focus();
            await screen("project-preview-run-in-focused");
          },
        );
        const hidePreview = page.getByRole("button", { name: "Hide the side" });
        if (await hidePreview.isVisible()) await hidePreview.click();

        // The split task: its agents under its row (in the task's own state they fold into one line first).
        await press("task-agents", async () => {
          await row("Write the notes").click();
          const alike = list.getByTestId("agents-alike").first();
          if (await alike.isVisible()) await alike.click();
          await list.getByTestId("agent-row").first().waitFor({ timeout: 5000 });
        });
        // A task that writes: its live line, the composer, its menus and the side.
        await row("Stream the notes").click();
        const centre = page.getByTestId("centre-place");
        // The scripted agent may still be thinking: its live line comes later, if at all.
        await centre
          .getByTestId("task-live")
          .waitFor({ timeout: 10000 })
          .catch(() => {});
        await screen("task-working");
        await press(
          "task-access",
          async () => {
            await centre.getByTestId("task-more").click();
            await page.getByRole("menuitem", { name: /^Access/ }).click();
          },
          async () => {
            for (const level of ["auto", "bypass"]) {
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
        for (const tab of await page.getByTestId("side-rail").getByRole("tab").all()) {
          const id = ((await tab.getAttribute("data-testid")) ?? "side-tab").replace("side-tab-", "");
          // A press on the open button hides the side.
          if ((await tab.getAttribute("aria-selected")) !== "true") await tab.click();
          await screen(`side-${id}`);
        }
        // The project's git diff of a new file with long lines, scrolled sideways: the line numbers stay.
        await page.getByTestId("side-tab-git").click();
        // The commit box with its field focused: the focus ring shows.
        await press("git-commit-focused", () => side.getByRole("textbox", { name: "Commit message" }).focus());
        if ((await page.getByTestId("side-tab-git").getAttribute("aria-selected")) !== "true")
          await page.getByTestId("side-tab-git").click();
        await press("git-diff", async () => {
          await page.locator('[data-path$="LongName.swift"]:visible').first().click();
          await page
            .getByTestId("git-diff")
            .locator(".hunks")
            .evaluate((el) => {
              el.scrollLeft = 240;
            });
        });
        // Escape after the diff may have closed the side already.
        const hide = page.getByRole("button", { name: "Hide the side" });
        if (await hide.isVisible()) await hide.click();

        // A task waiting on a command: the approval box in the dock.
        await row("Harsh 1").click();
        await centre
          .getByRole("button", { name: /^Allow once/ })
          .first()
          .waitFor({ timeout: 10000 })
          .catch(() => {});
        await screen("approval");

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
      } catch (err) {
        await page.screenshot({ path: join(out, `${tag}-failed.png`) }).catch(() => {});
        found.push({ screen: tag, check: "walk", what: String(err).split("\n")[0] ?? "" });
      }
      await context.close();
    }
  }
  return { out, found };
}
