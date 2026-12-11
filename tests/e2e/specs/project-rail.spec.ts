import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { callCore, expect, expectAccessible, loadProject, stopAgents, test } from "../test";

// The project rail (docs/specs/project-rail.md) in the real window: a count
// on the avatar only for what waits, a group as a word over its projects,
// Home over all, quiet projects behind +N, the panel's filter, and the keys
// between the rail and the panel. axe on each panel.

test.afterEach(({ page }) => stopAgents(page));

test("the rail shows what waits, opens a group, Home and a quiet project, and passes axe", async ({ page }) => {
  const url = process.env.OVRA_URL ?? "";
  const dirs = ["ios", "api", "dots"].map((name) => {
    const dir = mkdtempSync(join(tmpdir(), `ovra-rail-${name}-`));
    writeFileSync(join(dir, "README.md"), `${name}\n`);
    return dir;
  });
  const [ios, api, dots] = (await callCore(
    url,
    dirs.map((root) => ({ method: "projects.add", params: { root } })),
  )) as { id: string }[];
  if (!ios || !api || !dots) throw new Error("projects not added");
  await callCore(url, [
    { method: "projects.group", params: { name: "spark", projects: [ios.id, api.id] } },
    // One asks before it changes a file; the other streams on.
    {
      method: "orchestration.start",
      params: { project: ios.id, prompt: "Fix the login", solo: true, access: "ask_first" },
    },
    { method: "orchestration.start", params: { project: api.id, prompt: "Stream the search", solo: true } },
  ]);
  await page.addInitScript(
    (ids) => localStorage.setItem("ovra.projects", JSON.stringify(ids)),
    [ios.id, api.id, dots.id],
  );
  await loadProject(page, dirs[0] as string);
  const rail = page.getByRole("navigation", { name: "Projects" });
  const panel = page.getByRole("navigation", { name: "Tasks" });

  // What waits is a count on its project and summed on its group; work going on is not shown; dots is quiet.
  const iosAvatar = rail.locator(`[data-rail="project:${ios.id}"]`);
  await expect(iosAvatar).toHaveAccessibleName(`${basename(dirs[0] as string)}, 1 needs you`);
  await expect(rail.locator(`[data-rail="project:${api.id}"]`)).toHaveAccessibleName(basename(dirs[1] as string));
  await expect(rail.getByRole("button", { name: "Open group spark, 1 needs you" })).toBeVisible();
  await expect(rail.getByRole("button", { name: "1 quiet project" })).toHaveText("+1");
  await expect(panel.getByRole("heading", { name: basename(dirs[0] as string) })).toBeVisible();
  await expectAccessible(page, "on a project's panel", 'nav[aria-label="Projects"], nav[aria-label="Tasks"]');

  // The group: its Coordinator first, then each project's tasks under its name.
  await rail.getByRole("button", { name: /^Open group spark/ }).click();
  await expect(panel.locator(".crumb")).toHaveText("Group · 2 projects");
  await expect(panel.locator("[data-row]").first()).toHaveAttribute("data-row", /^group:/);
  await expect(panel.getByRole("button", { name: /Fix the login/ })).toBeVisible();
  await expect(panel.getByRole("button", { name: /Stream the search/ })).toBeVisible();
  await expectAccessible(page, "on a group's panel", 'nav[aria-label="Tasks"]');

  // Home: what waits in every project, one row, opened in its project.
  await rail.getByRole("button", { name: "Home" }).click();
  await expect(panel.getByRole("heading", { name: "Needs you · 1" })).toBeVisible();
  await expectAccessible(page, "on Home's panel", 'nav[aria-label="Tasks"]');
  await panel.getByRole("button", { name: /Fix the login/ }).click();
  await expect(page.getByRole("main", { name: "Task" })).toBeVisible();
  await expect(iosAvatar).toHaveAttribute("aria-current", "true");

  // Keys: Left from a row to the rail, Down along it, Right back into the panel.
  await panel.getByRole("button", { name: /Fix the login/ }).focus();
  await page.keyboard.press("ArrowLeft");
  await expect(iosAvatar).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await expect(panel.locator(":focus")).toHaveCount(1);

  // The filter: Mod+F in the list, a word marks the rows, Esc gives them back.
  await page.keyboard.press("ControlOrMeta+F");
  const field = panel.getByRole("searchbox", { name: "Filter tasks" });
  await expect(field).toBeFocused();
  await field.fill("login");
  await expect(panel.locator("[data-row] mark")).toHaveText("login");
  await expectAccessible(page, "with the filter open", 'nav[aria-label="Tasks"]');
  await page.keyboard.press("Escape");
  await expect(field).toBeHidden();

  // +1 lists the quiet project, its field taking the keys; Enter opens the first.
  await rail.getByRole("button", { name: "1 quiet project" }).click();
  await expect(page.getByRole("searchbox", { name: "Find a project" })).toBeFocused();
  await expectAccessible(page, "in the quiet projects' list", '[role="dialog"][aria-label="Projects"]');
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("project-name")).toContainText(basename(dirs[2] as string));
  await expect(rail.locator(`[data-rail="project:${dots.id}"]`)).toHaveAttribute("aria-current", "true");
});
