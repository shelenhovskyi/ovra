import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { callCore, clickWhenArmed, expect, loadProject, stopAgents, test } from "../test";

// A task's own web page in Preview without a dev server (`servers.page`): the
// daemon serves it for real. Tasks that start with "Site" write
// site/index.html. An agent's own `open_in_ui` of a page is in the unit tests.

function daemonUrl(): string {
  const url = process.env.OVRA_URL;
  if (!url) throw new Error("OVRA_URL is not set; globalSetup did not run");
  return url;
}
test.afterEach(({ page }) => stopAgents(page));

test("the page a task made shows in Preview with one press, reloads when it changes, and Point at fills the reply", async ({
  page,
}) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-preview-"));
  writeFileSync(join(dir, "README.md"), "readme\n");
  const git = (...args: string[]) => execFileSync("git", args, { cwd: dir });
  git("init", "-q", "-b", "main");
  git("-c", "user.name=e2e", "-c", "user.email=e2e@example.invalid", "commit", "-q", "--allow-empty", "-m", "start");
  await loadProject(page, dir);
  await page.getByRole("button", { name: /^How it runs/ }).click();
  await page.getByRole("menuitemradio", { name: /^In my folder/ }).click();
  await page.getByRole("textbox", { name: "Tell the Coordinator what to do" }).fill("Site: make slides");
  await page.keyboard.press("ControlOrMeta+Enter");
  await page.getByRole("navigation", { name: "Tasks" }).getByRole("button", { name: /^Site/ }).click();
  const write = page.getByTestId("centre-dock").getByRole("group", { name: "Approval: Wants to change a file" });
  await clickWhenArmed(page, write.getByRole("button", { name: /^Allow once/ }), { goOn: true });

  // One press from the dock, before Keep or Discard: the side opens on Preview with the page, served without a server.
  const line = page.getByTestId("preview-line");
  await expect(line).toContainText("site/index.html");
  await line.getByRole("button", { name: "Open preview" }).click();
  const frame = page.getByTestId("host-frame");
  // Where this machine has a sandbox for agents, the page runs no script and shows in the app only: never in a tab.
  const project = await page.evaluate(() => localStorage.getItem("ovra.project"));
  const [answer] = (await callCore(daemonUrl(), [
    { method: "servers.page", params: { project, path: "site/index.html" } },
  ])) as { scripts: boolean }[];
  if (!answer?.scripts) {
    await expect(frame).toContainText("their pages show in the Ovra app only");
    await expect(frame.locator("iframe")).toHaveCount(0);
    return;
  }
  await expect(frame.locator("iframe")).toHaveAttribute(
    "src",
    /^http:\/\/localhost:\d+\/[0-9a-f]{32}\/site\/index\.html$/,
  );
  const site = page.frameLocator("[data-testid=host-frame] iframe");
  await expect(site.getByRole("heading", { name: "Slides" })).toBeVisible();

  // A change on disk shows without a press.
  writeFileSync(join(dir, "site/index.html"), '<!doctype html><h1 id="title">Slides, take two</h1>\n');
  await expect(site.getByRole("heading", { name: "Slides, take two" })).toBeVisible();

  // Point at, then a click on the heading: its place goes into the task's reply box.
  await frame.getByRole("button", { name: "Point at" }).click();
  await site.getByRole("heading", { name: "Slides, take two" }).click();
  await expect(page.getByRole("textbox", { name: "Message to Claude" })).toHaveValue(
    /^On the page site\/index\.html, this element: `h1#title` \("Slides, take two"\)/,
  );
});
