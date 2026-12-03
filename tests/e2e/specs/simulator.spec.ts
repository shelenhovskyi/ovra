import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, test } from "../test";

// The fake daemon is a Mac with one iPhone that is not running (FakeSimulators::mac). One daemon per worker
// shares it, and a running simulator shows the tab anywhere: the tests run one after the other.
test.describe.configure({ mode: "serial" });
test("a mobile project gets a Simulator tab that starts, shows and stops the iPhone", async ({ page }) => {
  const url = process.env.OVRA_URL;
  if (!url) throw new Error("OVRA_URL is not set; globalSetup did not run");
  const dir = mkdtempSync(join(tmpdir(), "ovra-sim-"));
  mkdirSync(join(dir, "App.xcodeproj"));
  writeFileSync(join(dir, "App.xcodeproj/project.pbxproj"), "// fake\n");
  await loadProject(page, dir, url);
  await page.getByTestId("centre-side").click();
  const side = page.getByTestId("side");
  await side.getByTestId("side-tab-simulator").click();
  const sim = side.getByTestId("simulator");
  await sim.getByRole("listitem").filter({ hasText: "iPhone 16" }).getByRole("button", { name: "Start" }).click();

  // Running: its screen fills the tab, takes a click, and Stop brings the list back.
  const screen = sim.getByTestId("simulator-screen");
  await expect(screen).toBeVisible();
  await screen.click();
  await expect(sim.getByRole("alert")).toBeHidden();
  await sim.getByRole("button", { name: "Stop" }).click();
  await expect(sim.getByRole("button", { name: "Start" })).toBeVisible();
});

test("a project that is no mobile app has no Simulator tab", async ({ page }) => {
  const url = process.env.OVRA_URL;
  if (!url) throw new Error("OVRA_URL is not set; globalSetup did not run");
  const dir = mkdtempSync(join(tmpdir(), "ovra-nosim-"));
  writeFileSync(join(dir, "README.md"), "readme\n");
  await loadProject(page, dir, url);
  await page.getByTestId("centre-side").click();
  await expect(page.getByTestId("side-tab-preview")).toBeVisible();
  await expect(page.getByTestId("side-tab-simulator")).toHaveCount(0);
});
