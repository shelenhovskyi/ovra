import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fakePhoneAccess } from "../phone-fake";
import { expect, loadProject, test } from "../test";

test("the top bar's controls never lie over each other, from a wide window down to the narrowest", {
  tag: "@look",
}, async ({ page }) => {
  // Everything the bar can show at once: a long project name, its branch, Needs you, N running and phone access on.
  const dir = join(mkdtempSync(join(tmpdir(), "ovra-top-bar-")), "a-project-with-a-rather-long-name");
  mkdirSync(dir);
  writeFileSync(join(dir, "README.md"), "# demo\n");
  const git = (...args: string[]) => execFileSync("git", args, { cwd: dir });
  git("init", "-q", "-b", "feature/a-long-branch-name");
  git("config", "user.name", "e2e");
  git("config", "user.email", "e2e@example.invalid");
  git("add", ".");
  git("commit", "-q", "-m", "start");
  // What waits too: a commit to push and a change not committed.
  const remote = `${dirname(dir)}/remote.git`;
  execFileSync("git", ["init", "-q", "--bare", remote]);
  git("remote", "add", "origin", remote);
  git("push", "-q", "-u", "origin", "feature/a-long-branch-name");
  writeFileSync(join(dir, "NOTES.md"), "notes\n");
  git("add", "NOTES.md");
  git("commit", "-q", "-m", "notes");
  writeFileSync(join(dir, "README.md"), "# demo, changed\n");
  const emit = await fakePhoneAccess(page, { enabled: true });
  await loadProject(page, dir);
  const bar = page.getByTestId("top-bar");
  await expect(bar.getByTestId("phone-indicator")).toBeVisible();
  emit({ type: "terminals.command", data: { id: "e2e-term", command: { line: "npm run dev", since_ms: Date.now() } } });
  emit({
    type: "permissions.requested",
    data: {
      id: "e2e-ask",
      session: "e2e-session",
      project: "e2e-project",
      tool: "Bash",
      input: { command: "npm test" },
      title: null,
    },
  });
  await expect(bar.getByTestId("running-button")).toBeVisible();
  await expect(bar.getByTestId("needs-button")).toHaveText(/1$/);
  await expect(bar.getByTestId("top-state")).toHaveText(" · 1 changed · 1 to push");
  const controls = bar.locator(":is(button, [role=button]):visible");
  // As in a browser tab, then as the desktop app's title bar, with room for the traffic lights.
  const widths = [1280, 1024, 960, 900, 800, 760, 700, 640];
  for (const [chrome, width] of [
    ...widths.map((w) => ["tab", w] as const),
    ...widths.map((w) => ["overlay", w] as const),
  ]) {
    if (chrome === "overlay")
      await page.evaluate(() => document.documentElement.setAttribute("data-chrome", "overlay"));
    await page.setViewportSize({ width, height: 600 });
    // The narrow layout follows the resize a frame or two later: poll until it holds.
    await expect
      .poll(
        () =>
          controls.evaluateAll((all) => {
            const boxes = all
              .map((el) => ({ el, box: el.getBoundingClientRect() }))
              .filter(({ box }) => box.width > 1)
              .sort((a, b) => a.box.left - b.box.left);
            const wrong: string[] = [];
            const name = (el: Element) =>
              el.getAttribute("data-testid") ?? el.getAttribute("aria-label") ?? el.textContent?.trim();
            // The project's name keeps a few letters at every width, under the traffic lights too: words fold first.
            const project = document.querySelector("[data-testid=top-bar] .switcher .label");
            if (project && project.clientWidth < 24) wrong.push(`project name ${project.clientWidth} px`);
            // The branch keeps a dozen letters while it shows: the words beside it give way first.
            const branch = document.querySelector<HTMLElement>("[data-testid=top-branch] .name");
            if (branch?.offsetParent && branch.clientWidth < 80) wrong.push(`branch name ${branch.clientWidth} px`);
            for (const [i, { el, box }] of boxes.entries()) {
              if (box.left < 0 || box.right > window.innerWidth + 0.5) wrong.push(`${name(el)} out of the window`);
              // The project's name and its branch give way with an ellipsis; the rest keep their words whole.
              const shrinks = el.matches("[data-testid=project-name], [data-testid=top-branch]");
              if (!shrinks && el.scrollWidth > el.clientWidth + 1) wrong.push(`${name(el)} cut`);
              const next = boxes[i + 1];
              if (next && next.box.left < box.right - 0.5) wrong.push(`${name(el)} under ${name(next.el)}`);
            }
            return wrong;
          }),
        { intervals: [25], message: `${chrome} at ${width} px` },
      )
      .toEqual([]);
  }
  emit({ type: "permissions.resolved", data: { id: "e2e-ask", decision: "deny" } });
  emit({ type: "terminals.exited", data: { id: "e2e-term", code: 0 } });
  rmSync(dirname(dir), { recursive: true, force: true });
});
