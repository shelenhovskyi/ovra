// Settings' commands: open the window, and each pane on its own, so the
// palette finds "proxy" or "permissions" and goes straight there.

import { setupAsks } from "../agents/setup/asks.svelte";
import { registerCommand } from "../keys/commands";
import { PANES, type PaneId, settings } from "./panes.svelte";
import { settingsWindow } from "./window.svelte";

/** Shows Settings, on `pane` or the one it showed last. */
export function openSettings(pane?: PaneId): void {
  if (pane) settings.pane = pane;
  settingsWindow.show();
}

function askSetup(what: "path" | "account"): void {
  setupAsks[what] = true;
  openSettings("agents");
}

/** Registers the commands, with `board` those of the board's panes; returns a function that unregisters them. */
export function registerSettingsCommands(board = false): () => void {
  const off = [
    registerCommand({
      id: "settings.open",
      title: "Open settings",
      keys: "Mod+,",
      category: "Settings",
      keywords: ["preferences", "options"],
      // The key that opened Settings closes it, as the gear and Reviews' key do.
      run: () => (settingsWindow.open ? settingsWindow.close() : openSettings()),
    }),
    // An optional pane is reached from its switch, not from the palette.
    ...PANES.filter((pane) => !pane.optional && pane.only !== (board ? "old" : "board")).map((pane) =>
      registerCommand({
        id: `settings.${pane.id}`,
        title: pane.title,
        category: "Settings",
        keywords: pane.keywords,
        run: () => openSettings(pane.id),
      }),
    ),
    // The board has no Agents column: these open Settings > Agents on the field or form asked for.
    ...(board
      ? [
          registerCommand({
            id: "agents.add_account",
            title: "Use another account…",
            category: "Agents",
            keywords: ["account", "sign in", "work", "personal"],
            run: () => askSetup("account"),
          }),
          registerCommand({
            id: "agents.set_claude_path",
            title: "Set path to claude…",
            category: "Agents",
            keywords: ["executable", "install", "binary"],
            run: () => askSetup("path"),
          }),
        ]
      : []),
  ];
  return () => {
    for (const unregister of off) unregister();
  };
}
