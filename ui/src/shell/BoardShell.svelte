<script lang="ts">
// The board's window (docs/specs/redesign-board.md, 2.2; ADR 0020): the top
// bar, the board, the sheet over its columns 2 and 3, and Settings as the
// only modal window. It mounts the same stores, palette, notifications and
// prompts as the classic `Shell`, so both run from one build until the
// switch (`which.ts`) goes. The window never scrolls: the columns and the
// sheet scroll on their own.
import { tick, untrack } from "svelte";
import { approvalQueue } from "../approvals/queue.svelte";
import CodeSheet from "../code/CodeSheet.svelte";
import { persistOpenFiles } from "../editor/open-files.svelte";
import Board from "../home/Board.svelte";
import { reviewInbox } from "../inbox/reviews.svelte";
import Keybindings from "../keys/Keybindings.svelte";
import Announcer from "../kit/Announcer.svelte";
import type { Transport } from "../lib/transport";
import { registerMachineCommands } from "../machines/commands";
import LinkBanner from "../machines/LinkBanner.svelte";
import ContextMenu from "../menu/ContextMenu.svelte";
import Notifications from "../notify/Notifications.svelte";
import Palette from "../palette/Palette.svelte";
import { registerSettingsCommands } from "../settings/commands";
import Settings from "../settings/Settings.svelte";
import { settingsWindow } from "../settings/window.svelte";
import { sheetKey, sheetMemory } from "../sheet/memory.svelte";
import Sheet from "../sheet/Sheet.svelte";
import SheetHost from "../sheet/SheetHost.svelte";
import { registerViewSheets } from "../sheet/views";
import { Connection } from "./connection.svelte";
import { provideOvra } from "./context";
import { rememberedProject, rememberProject, restoreProject } from "./last-project";
import TopBar from "./TopBar.svelte";
import WindowState from "./WindowState.svelte";
import { registerShellSwitch } from "./which";
import { type SheetTarget, Workspace } from "./workspace.svelte";

let { transport, workspace = new Workspace() }: { transport: Transport; workspace?: Workspace } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
// The stores the classic window mounts, one per transport: the areas read the same ones.
// svelte-ignore state_referenced_locally
approvalQueue(transport);
// svelte-ignore state_referenced_locally
const reviews = reviewInbox(transport);
// The open project's reviews: the cards, the Needs you list and every task's Review tab read them.
$effect(() => {
  const project = workspace.project?.id ?? null;
  untrack(() => void reviews.show(project).catch(() => {}));
});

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

const connection = new Connection();
$effect(() => untrack(() => connection.watch(transport)));
/** What takes the whole window instead of the board, if anything. */
const whole = $derived(
  connection.status === "refused"
    ? "refused"
    : connection.status === "closed"
      ? "lost"
      : !workspace.project && !restoring && connection.status === "open"
        ? "start"
        : null,
);

const sheet = $derived(workspace.place.sheet);
/** "Hide board": the sheet covers column 1 too. */
const wide = $derived(sheet ? sheetMemory.of(sheetKey(sheet)).wide : false);
let board: HTMLElement | null = null;

// Each project opens on the sheet it showed last; a task's tab is what it opens on next time.
$effect(() => {
  const project = workspace.project?.id ?? null;
  untrack(() => {
    workspace.place.sheet = project ? sheetMemory.openIn(project) : null;
    workspace.back = null;
  });
});
$effect(() => {
  const shown = sheet ? $state.snapshot(sheet) : null;
  untrack(() => {
    const project = workspace.project?.id;
    if (project) sheetMemory.setOpen(project, shown);
    if (shown?.kind === "task" && sheetMemory.of(sheetKey(shown)).tab !== shown.tab)
      sheetMemory.set(sheetKey(shown), { tab: shown.tab });
  });
});

// The columns under the sheet are covered: the board's first three children
// are its columns; what follows (the new-task dialog over a sheet) never is.
$effect(() => {
  const covered = sheet ? (wide ? 3 : 2) : 0;
  [...(board?.children ?? [])].forEach((column, index) => {
    column.toggleAttribute("inert", index < 3 && index >= 3 - covered);
  });
});

/** What had the focus when a sheet opened: it gets it back when the sheet closes. */
let opener: HTMLElement | null = null;
let lastOpen: SheetTarget | null = null;
$effect.pre(() => {
  const now = sheet;
  untrack(() => {
    const before = lastOpen;
    lastOpen = now;
    if (now && !before) {
      const active = document.activeElement;
      opener = active instanceof HTMLElement && active !== document.body ? active : null;
    } else if (!now && before) {
      const to = opener;
      opener = null;
      void tick().then(() => focusBack(to, before));
    }
  });
});

/** Back to what opened the sheet, else to the task's card, else to the board. */
function focusBack(to: HTMLElement | null, closed: SheetTarget): void {
  // Gone with the window, or another sheet opened meanwhile.
  if (workspace.place.sheet || !board?.isConnected) return;
  const card =
    closed.kind === "task" ? board.querySelector<HTMLElement>(`[data-card="${CSS.escape(closed.session)}"]`) : null;
  const target = [to, card].find((element) => element?.isConnected && !element.closest("[inert]")) ?? board;
  target.focus();
}

$effect(() => {
  const off = [
    registerSettingsCommands(true),
    registerMachineCommands(),
    registerShellSwitch("board"),
    registerViewSheets(workspace),
  ];
  return () => {
    for (const unregister of off) unregister();
  };
});
</script>

<Keybindings />
<div class="board-shell" data-testid="board-shell">
  {#if transport.remote}<LinkBanner remote={transport.remote} />{/if}
  <TopBar />
  <div class="places" inert={!!whole}>
    <!-- The board (track H) draws its three columns straight into this grid. -->
    <main class="board" aria-label="Board" data-testid="board" tabindex="-1" bind:this={board}>
      {#if workspace.project}<Board />{/if}
    </main>
    {#if workspace.project}
      <!-- The project's Code stays mounted while hidden: its tabs, terminals and keys live on (track K). -->
      <div class="sheet-place" class:wide hidden={sheet?.kind !== "code"} data-sheet-key="code">
        <Sheet label="Code" active={sheet?.kind === "code"}>
          {#snippet title()}Code <span class="sub">The whole project, as it is on your disk</span>{/snippet}
          {#snippet body()}<CodeSheet />{/snippet}
        </Sheet>
      </div>
    {/if}
    {#if sheet && sheet.kind !== "code"}
      {#key sheetKey(sheet)}
        <div class="sheet-place" class:wide data-sheet-key={sheetKey(sheet)}><SheetHost target={sheet} /></div>
      {/key}
    {/if}
  </div>
  {#if whole}
    <div class="whole"><WindowState kind={whole} wasOpen={connection.wasOpen} /></div>
  {/if}
  {#if settingsWindow.open}<Settings board />{/if}
  <Notifications board />
  <ContextMenu />
  {#if workspace.paletteOpen}<Palette />{/if}
  <!-- The window's one live region: the Needs you count, cards that moved, Undo lines. -->
  <Announcer />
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
  .board-shell > :global(header) {
    grid-row: 2;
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
  .board:focus {
    outline: 0;
  }
  /* Over columns 2 and 3 exactly; column 1 stays where it is. */
  .sheet-place {
    z-index: 1;
    grid-area: 1 / 2 / 2 / 4;
    min-width: 0;
    min-height: 0;
  }
  .sheet-place.wide {
    grid-column: 1 / 4;
  }
  /* Over the board and every sheet, which stay as they were under it. */
  .whole {
    z-index: 2;
    grid-row: 3;
    min-height: 0;
    background: var(--s0);
  }
  .sub {
    margin-inline-start: var(--sp-2);
    font-weight: 400;
    color: var(--text-2);
  }
  .sheet-place[hidden] {
    display: none;
  }
</style>
