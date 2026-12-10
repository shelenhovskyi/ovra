<script lang="ts">
// Mounted once by the shell: registers the built-in commands and listens for shortcuts and the menu bar.

import { untrack } from "svelte";
import { agentPrefs } from "../agents/prefs.svelte";
import { registerEditorCommands } from "../editor/commands";
import { registerFileCommands } from "../editor/file-commands";
import { undoLast } from "../kit/app-undo";
import { registerPaletteCommands } from "../palette/commands";
import { useOvra } from "../shell/context";
import { installAppUndo, installEditKeys } from "./edit-keys";
import { installKeybindings, runMenuCommand } from "./keybindings";

const { transport, workspace } = useOvra();

$effect(() => {
  const unregister = registerPaletteCommands(workspace);
  const unregisterEditor = registerEditorCommands(workspace);
  const unregisterFile = registerFileCommands(workspace, transport);
  const uninstall = installKeybindings(window);
  const offUndo = installAppUndo(window, () => undoLast(document));
  const offMenu = transport.onMenu?.(runMenuCommand);
  const setEditKeys = transport.setEditKeys?.bind(transport);
  const offEditKeys = setEditKeys
    ? installEditKeys(window, (keys) => void setEditKeys(keys).catch(() => {}))
    : undefined;
  // The Web Inspector as Settings > Extras left it; a release build starts without one.
  if (untrack(() => agentPrefs.webInspector)) void transport.setDevtools?.(true, false).catch(() => {});
  return () => {
    offEditKeys?.();
    offUndo();
    uninstall();
    offMenu?.();
    unregister();
    unregisterEditor();
    unregisterFile();
  };
});
</script>
