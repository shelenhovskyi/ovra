import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { callCore, expect, loadProject, stopAgents, test } from "../test";

// The open row moves from the row left to the row pressed in one step, never by way of another row. The
// owner saw it pass through the Coordinator and back (2026-12-11): a task of another block made its project
// the window's first, which opens on the Coordinator, and only then opened the task.

test.afterEach(({ page }) => stopAgents(page));

test("a press on a row moves the open row straight to it: within a task, a project and across a group's projects", async ({
  page,
}) => {
  const url = process.env.OVRA_URL ?? "";
  const dirs = ["alpha", "bravo"].map((name) => {
    const dir = mkdtempSync(join(tmpdir(), `ovra-select-${name}-`));
    writeFileSync(join(dir, "README.md"), `${name}\n`);
    return dir;
  });
  const [alpha, bravo] = (await callCore(
    url,
    dirs.map((root) => ({ method: "projects.add", params: { root } })),
  )) as { id: string }[];
  if (!alpha || !bravo) throw new Error("projects not added");
  await callCore(url, [
    { method: "orchestration.start", params: { project: alpha.id, prompt: "Write the notes" } },
    { method: "orchestration.start", params: { project: alpha.id, prompt: "Alpha solo", solo: true } },
    { method: "orchestration.start", params: { project: bravo.id, prompt: "Bravo one", solo: true } },
    { method: "orchestration.start", params: { project: bravo.id, prompt: "Bravo two", solo: true } },
  ]);
  // One group, so the panel holds both projects' tasks (the rail shows one project or one group at a time).
  const [group] = (await callCore(url, [
    { method: "projects.group", params: { name: "pair", projects: [alpha.id, bravo.id] } },
  ])) as { id: string }[];
  if (!group) throw new Error("group not made");
  await page.addInitScript(
    ([ids, scope]) => {
      localStorage.setItem("ovra.projects", JSON.stringify(ids));
      localStorage.setItem("ovra.list.scope", JSON.stringify(scope));
    },
    [[alpha.id, bravo.id], { group: group.id }] as const,
  );
  await loadProject(page, dirs[0] as string);
  const list = page.getByRole("navigation", { name: "Tasks" });
  const row = (start: string) => list.locator("[data-row]").filter({ hasText: new RegExp(`^\\s*${start}`) });
  for (const start of ["Write the notes", "docs", "Alpha solo", "Bravo one", "Bravo two"])
    await expect(row(start)).toHaveCount(1);

  // Every open row the list holds after each change of the page, from the press until it settles.
  await page.evaluate(() => {
    const nav = document.querySelector<HTMLElement>("nav[aria-label=Tasks]");
    if (!nav) throw new Error("no list");
    const open = () =>
      [...nav.querySelectorAll('[aria-current="page"]')]
        .map((e) => e.closest<HTMLElement>("[data-row]")?.dataset.row ?? "?")
        .join("+") || "none";
    const seen: string[] = [];
    (window as unknown as { seen: string[] }).seen = seen;
    new MutationObserver(() => {
      const now = open();
      if (seen.at(-1) !== now) seen.push(now);
    }).observe(nav, { subtree: true, childList: true, attributes: true, attributeFilter: ["aria-current"] });
  });
  const press = async (start: string, coordinator?: string) => {
    await page.evaluate(() => (window as unknown as { seen: string[] }).seen.splice(0));
    const target = coordinator ? list.locator(`[data-row="${coordinator}"]`) : row(start);
    await target.click();
    await expect(target).toHaveAttribute("aria-current", "page");
    const id = await target.getAttribute("data-row");
    const seen = await page.evaluate(() => (window as unknown as { seen: string[] }).seen);
    expect(seen, `open rows on the way to ${start}`).toEqual([id]);
  };
  await press("Write the notes"); // the Coordinator to a task
  await press("docs"); // a task to its part
  await press("Alpha solo"); // a part to a task of the block
  await press("Bravo one"); // across blocks
  await press("Bravo two"); // within the other block
  await press("docs"); // across blocks, onto a part
  await press("Coordinator", `group:${group.id}`); // onto the group's Coordinator
  await press("Write the notes"); // from it to a task of the first block
});
