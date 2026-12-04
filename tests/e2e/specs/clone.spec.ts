import { existsSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, skipFirstTask, test } from "../test";

function daemonUrl(): string {
  const url = process.env.OVRA_URL;
  if (!url) throw new Error("OVRA_URL is not set; globalSetup did not run");
  return url;
}

// The fake forge makes a small repository in place of a download; an address
// with /hold/ waits to be stopped and one with /missing/ finds nothing.
test("clones a repository from its address into a new project, and Stop leaves no folder", async ({ page }) => {
  const parent = mkdtempSync(join(tmpdir(), "ovra-clone-"));
  await page.goto(daemonUrl());
  const start = page.getByTestId("project-list");
  await start.getByRole("button", { name: "Clone…" }).click();
  const form = start.getByRole("form", { name: "Clone a repository" });
  const url = form.getByRole("textbox", { name: "Repository address" });
  await expect(url).toBeFocused();
  await form.getByRole("textbox", { name: "In folder" }).fill(parent);

  await url.fill("https://example.com/hold/big.git");
  await expect(form.getByRole("textbox", { name: "Name" })).toHaveValue("big");
  await form.getByRole("button", { name: "Clone", exact: true }).click();
  // On CI the answer to the click came late only while another worker started claude-driver's
  // own daemon and its sandboxed fake-claude: a step of its own, not the 2.4 s default.
  await expect(form.getByTestId("clone-progress")).toHaveText("Downloading · 42%", { timeout: 6_000 });
  await expect(form.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "42");
  await form.getByRole("button", { name: "Stop" }).click();
  await expect(form.getByTestId("clone-progress")).toHaveCount(0);
  expect(existsSync(join(parent, "big"))).toBe(false);

  await url.fill("https://example.com/missing/gone.git");
  await form.getByRole("button", { name: "Clone", exact: true }).click();
  await expect(form.getByRole("alert")).toHaveText("No repository at that address, or your account cannot see it.");

  await url.fill("git@github.com:owner/demo.git");
  await form.getByRole("button", { name: "Clone", exact: true }).click();
  await skipFirstTask(page);
  await expect(page.getByTestId("project-name")).toHaveText("demo");
  expect(existsSync(join(parent, "demo", "README.md"))).toBe(true);
});
