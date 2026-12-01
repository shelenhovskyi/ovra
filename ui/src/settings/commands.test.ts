import { expect, it } from "vitest";
import { setupAsks } from "../agents/setup/asks.svelte";
import { listCommands } from "../keys/commands";
import { registerSettingsCommands } from "./commands";
import { settings } from "./panes.svelte";
import { settingsWindow } from "./window.svelte";

it("on the board, Use another account… and Set path to claude… open Settings > Agents on what they ask for", async () => {
  const off = registerSettingsCommands(true);
  const run = (id: string) =>
    listCommands()
      .find((c) => c.id === id)
      ?.run();
  await run("agents.add_account");
  expect([setupAsks.account, settings.pane, settingsWindow.open]).toEqual([true, "agents", true]);
  await run("agents.set_claude_path");
  expect(setupAsks.path).toBe(true);
  off();
  settingsWindow.close();
  setupAsks.account = setupAsks.path = false;
  expect(listCommands().some((c) => c.id === "agents.add_account")).toBe(false);
});
