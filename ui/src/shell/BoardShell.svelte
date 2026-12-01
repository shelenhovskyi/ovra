<script lang="ts">
// The board's window (docs/specs/redesign-board.md, 2.2; ADR 0020): the top
// bar, the board, the sheet over its columns 2 and 3, and Settings as the
// only modal window. It mounts the same stores, palette, notifications and
// prompts as the classic `Shell`, so both run from one build until the
// switch (`which.ts`) goes. The window never scrolls: the columns and the
// sheet scroll on their own.
import { untrack } from "svelte";
import { approvalQueue } from "../approvals/queue.svelte";
import { persistOpenFiles } from "../editor/open-files.svelte";
import { reviewInbox } from "../inbox/reviews.svelte";
import Keybindings from "../keys/Keybindings.svelte";
import type { Transport } from "../lib/transport";
import { registerMachineCommands } from "../machines/commands";
import LinkBanner from "../machines/LinkBanner.svelte";
import ContextMenu from "../menu/ContextMenu.svelte";
import Notifications from "../notify/Notifications.svelte";
import Palette from "../palette/Palette.svelte";
import PairingPrompt from "../remote/PairingPrompt.svelte";
import { registerSettingsCommands } from "../settings/commands";
import Settings from "../settings/Settings.svelte";
import { settingsWindow } from "../settings/window.svelte";
import { provideOvra } from "./context";
import { rememberedProject, rememberProject, restoreProject } from "./last-project";
import { registerShellSwitch } from "./which";
import { Workspace } from "./workspace.svelte";

let { transport }: { transport: Transport } = $props();

const workspace = new Workspace();
// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
// The stores the classic window mounts, one per transport: the areas read the same ones.
// svelte-ignore state_referenced_locally
approvalQueue(transport);
// svelte-ignore state_referenced_locally
reviewInbox(transport);

$effect(() => persistOpenFiles(transport, workspace));

// The window opens the project it had before a reload; until that is decided, nothing is forgotten.
let restoring = $state(rememberedProject() !== null);
$effect(() =>
  untrack(() => {
    void restoreProject(transport, workspace).finally(() => {
      restoring = false;
    });
  }),
);
$effect(() => {
  const id = workspace.project?.id ?? null;
  untrack(() => {
    if (id || !restoring) rememberProject(id);
  });
});

$effect(() => {
  const off = [registerSettingsCommands(), registerMachineCommands(), registerShellSwitch("board")];
  return () => {
    for (const unregister of off) unregister();
  };
});
</script>

<Keybindings />
<div class="board-shell" data-testid="board-shell">
  {#if transport.remote}<LinkBanner remote={transport.remote} />{/if}
  <header class="top" data-testid="top-bar">
    <span class="project">{workspace.project?.name ?? ""}</span>
    <span class="end"><PairingPrompt /></span>
  </header>
  <div class="places">
    <main class="board" aria-label="Board" data-testid="board"></main>
  </div>
  {#if settingsWindow.open}<Settings />{/if}
  <Notifications />
  <ContextMenu />
  {#if workspace.paletteOpen}<Palette />{/if}
</div>

<style>
  .board-shell {
    position: relative;
    display: grid;
    grid-template-rows: auto auto minmax(0, 1fr);
    height: 100%;
    overflow: clip;
    background: var(--s0);
  }
  .top {
    grid-row: 2;
    display: flex;
    align-items: center;
    gap: var(--gap-ctl);
    min-width: 0;
    padding-inline: var(--pad-panel);
  }
  .project {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .end {
    margin-inline-start: auto;
  }
  .places {
    grid-row: 3;
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    column-gap: var(--gap-group);
    min-height: 0;
    padding: 0 var(--gap-island) var(--gap-island);
  }
  .board {
    grid-area: 1 / 1 / 2 / 4;
    display: grid;
    grid-template-columns: subgrid;
    min-height: 0;
  }
</style>
