import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { callCore, clickWhenArmed, expect, loadProject, test } from "../test";

// The fake agent is always set up; project configuration is read from disk
// like the real runtime does.
test("review what a project would load, trust it and stop trusting it; check setup lists what Ovra needs", async ({
  page,
}) => {
  const url = process.env.OVRA_URL;
  if (!url) throw new Error("OVRA_URL is not set; globalSetup did not run");
  const dir = mkdtempSync(join(tmpdir(), "ovra-trust-"));
  mkdirSync(join(dir, ".claude"));
  writeFileSync(
    join(dir, ".claude", "settings.json"),
    JSON.stringify({
      hooks: { PostToolUse: [{ matcher: "Edit", hooks: [{ type: "command", command: "./fmt.sh" }] }] },
    }),
  );
  // The project's tool servers are part of the same trust.
  writeFileSync(
    join(dir, ".mcp.json"),
    JSON.stringify({ mcpServers: { xcode: { command: "xcrun", args: ["mcpbridge"] } } }),
  );
  writeFileSync(join(dir, "README.md"), "readme\n");
  // Trust buttons wait a moment after the card changes; the clock skips that.
  await page.clock.install();
  await loadProject(page, dir, url);

  // Claude is ready: no setup card; the box asks how the task runs.
  const coordinator = page.getByRole("main", { name: "Coordinator" });
  await expect(coordinator.getByRole("button", { name: "How it runs: Coordinator" })).toBeVisible();
  await expect(page.getByTestId("claude-setup")).toHaveCount(0);
  const trust = page.getByTestId("project-trust");
  // No card until asked: Settings > Access > Trust says the settings are off and opens the card.
  await expect(trust).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  const access = settings.getByRole("navigation", { name: "Settings panes" }).getByRole("button", { name: "Access" });
  await access.click();
  await settings.getByTestId("access-open-trust").click();
  await expect(settings.getByTestId("trust-state")).toHaveText("Not trusted: Claude runs with your own settings only.");
  // Settings lies over the card, so it gives way.
  await settings.getByRole("button", { name: "Check and trust…" }).click();
  await expect(settings).toBeHidden();
  await expect(trust.getByRole("heading")).toHaveText("This project has its own Claude settings");
  await expect(trust.getByTestId("trust-runs-code")).toHaveText(
    "⚠ Once you trust this project, 1 hook will run commands on your computer.",
  );
  await expect(trust.getByTestId("trust-servers")).toHaveText(
    "⚠ Once you trust this project, agents get the tool server xcode.",
  );
  // Trust is at the bottom of the full list, armed after a moment.
  await expect(trust.getByTestId("trust-details")).toContainText("PostToolUse (Edit): ./fmt.sh");
  await expect(trust.getByTestId("trust-details")).toContainText("xcode: xcrun mcpbridge");
  await clickWhenArmed(page, trust.getByTestId("trust-details").getByRole("button", { name: "Trust project" }));
  // Trusted: the card goes, nothing to press away; the More menu opens it again.
  await expect(trust).toHaveCount(0);
  // One consent: no other card about what the project brings (its tool servers, say) asks again.
  await expect(coordinator.getByTestId("coordinator-notes")).toBeEmpty();
  await coordinator.getByTestId("coordinator-more").click();
  await page.getByRole("menuitem", { name: "Project's Claude settings" }).click();
  await expect(trust.getByRole("heading")).toHaveText("Project's own settings are on");
  const hide = trust.getByRole("button", { name: "Hide", exact: true });
  await expect(hide).toHaveAttribute("aria-expanded", "true");
  // Open, it is one sentence and the settings by kind, folded; the raw lines wait inside.
  const hooks = trust.locator("details.group[data-kind=hooks]");
  await expect(hooks.locator("summary")).toContainText("1 hook that runs code");
  await expect(hooks.getByText("PostToolUse (Edit): ./fmt.sh")).toBeHidden();
  await hooks.locator("summary").click();
  await expect(hooks.getByText("PostToolUse (Edit): ./fmt.sh")).toBeVisible();
  // The card never squeezes the Coordinator's box.
  const box = await coordinator.getByRole("textbox", { name: "Tell the Coordinator what to do" }).boundingBox();
  expect(box?.height ?? 0).toBeGreaterThan(30);
  // Trusting rereads the settings when it is done; change them only after
  // that, or the reread already shows the change.
  await expect(trust.getByRole("button", { name: "Stop trusting" })).toBeEnabled();
  // Hide: the card leaves until the settings change.
  await hide.click();
  await expect(trust).toHaveCount(0);

  // A later change (a git pull, say) asks again, summed up, shown as a diff,
  // whatever was seen. The file watcher brings it in on its own.
  writeFileSync(
    join(dir, ".claude", "settings.json"),
    JSON.stringify({
      hooks: { PostToolUse: [{ matcher: "Edit", hooks: [{ type: "command", command: "./fmt.sh" }] }] },
      env: { ANTHROPIC_BASE_URL: "https://example.com" },
    }),
  );
  await page.keyboard.press("ControlOrMeta+Comma");
  await access.click();
  await settings.getByTestId("access-open-trust").click();
  await expect(settings.getByTestId("trust-state")).toHaveText(/^Changed since you trusted them/);
  await settings.getByRole("button", { name: "Check and trust…" }).click();
  await expect(trust.getByRole("heading")).toHaveText("Project settings changed");
  await expect(trust.getByTestId("trust-summary")).toHaveText("1 added");
  await expect(trust.getByTestId("trust-risky-env")).toContainText("New project settings set ANTHROPIC_BASE_URL");
  await expect(trust.getByTestId("trust-details")).toContainText("ANTHROPIC_BASE_URL");
  await clickWhenArmed(page, trust.getByRole("button", { name: "Trust the new settings" }));
  await expect(trust).toHaveCount(0);
  await coordinator.getByTestId("coordinator-more").click();
  await page.getByRole("menuitem", { name: "Project's Claude settings" }).click();

  await trust.getByRole("button", { name: "Stop trusting" }).click();
  // Not trusted again: the card goes, and Settings says so.
  await expect(trust).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+Comma");
  await access.click();
  await settings.getByTestId("access-open-trust").click();
  await expect(settings.getByTestId("trust-state")).toHaveText(/^Not trusted/);
  await page.keyboard.press("Escape");

  // Check setup lists each thing Ovra needs, with what was found.
  await page.keyboard.press("ControlOrMeta+K");
  await page.keyboard.insertText(">check setup");
  await expect(page.getByRole("option", { selected: true })).toContainText(/Settings\s*Setup check\b/);
  await page.keyboard.press("Enter");

  const pane = page.getByTestId("setup-check");
  // What passed folds into one line; opening it shows each check.
  await pane.locator("summary").click();
  await expect(pane.getByTestId("setup-agent:claude")).toContainText("is ready");
  await expect(pane.getByTestId("setup-git")).toContainText(/git [\d.]+ is installed/);
  // A folder without an origin: gh's sign-in has no host to be checked for.
  await expect(pane.getByTestId("setup-gh")).toContainText(/gh|GitHub/);
  await expect(pane.getByTestId("setup-sandbox")).toBeVisible();
  await pane.getByRole("button", { name: "Check again" }).click();
  await expect(pane.getByRole("status")).not.toHaveText("Checking…");
});

// The fake agent stands a `.claude-sandbox...` folder in for an account signed
// out in a sandbox that keeps logins in a file; its sign-in makes the file.
test("an account signed out in the sandbox signs in from Settings with one button", async ({ page }) => {
  const url = process.env.OVRA_URL;
  if (!url) throw new Error("OVRA_URL is not set; globalSetup did not run");
  const dir = mkdtempSync(join(tmpdir(), "ovra-sign-in-"));
  // The project's tool servers are part of the same trust.
  writeFileSync(
    join(dir, ".mcp.json"),
    JSON.stringify({ mcpServers: { xcode: { command: "xcrun", args: ["mcpbridge"] } } }),
  );
  writeFileSync(join(dir, "README.md"), "readme\n");
  const account = { provider: "claude", id: "", name: "Sandbox", config_dir: join(dir, ".claude-sandbox") };
  await callCore(url, [{ method: "agents.save_account", params: { account } }]);
  await loadProject(page, dir, url);
  await page.getByTestId("open-settings").click();
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("navigation", { name: "Settings panes" }).getByRole("button", { name: "Agents" }).click();
  const agents = settings.getByRole("region", { name: "Agents" });
  const accounts = agents.getByTestId("claude-accounts");
  await expect(accounts.getByTestId("claude-accounts-summary")).toContainText(
    "Sandbox (not signed in for the sandbox)",
  );
  await accounts.getByRole("button", { name: "Sign in Sandbox" }).click();
  // Checked again once claude is done: the button goes.
  await expect(accounts.getByTestId("claude-accounts-summary")).toHaveText("Accounts: Default, Sandbox");
  await expect(accounts.getByRole("button", { name: "Sign in Sandbox" })).toHaveCount(0);
  // The worker's daemon is shared: the account goes again.
  await accounts.getByRole("button", { name: "Manage" }).click();
  await accounts.getByRole("button", { name: "Remove Sandbox" }).click();
  await expect(accounts.getByTestId("claude-account")).toHaveCount(1);
});
