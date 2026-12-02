<script lang="ts">
// The new window (docs/specs/redesign-list.md, W; ADR 0020 amended): the top
// bar, the list on the left, one thing in the centre (the Coordinator page or
// one task), the side beside it (closed by default; Half and Full lie over the
// window), Settings as the only modal window, the palette and notifications.
// It mounts the same stores as the classic `Shell` and the board. The window
// never scrolls: each place scrolls on its own. The places are slots that the
// list (L), Coordinator (P), centre (CT) and side (SD) tracks fill; until a
// track lands on main, its slot holds a plain stand-in.
import { untrack } from "svelte";
import { approvalQueue } from "../approvals/queue.svelte";
import TaskCentre from "../centre/TaskCentre.svelte";
import { persistOpenFiles } from "../editor/open-files.svelte";
import { reviewInbox } from "../inbox/reviews.svelte";
import { escapeInnermost } from "../keys/board-commands";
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
import { Connection } from "./connection.svelte";
import { provideOvra } from "./context";
import Icon from "./Icon.svelte";
import { rememberedProject, rememberProject, restoreProject } from "./last-project";
import TopBar from "./TopBar.svelte";
import WindowState from "./WindowState.svelte";
import { registerShellSwitch } from "./which";
import { Workspace } from "./workspace.svelte";

let { transport, workspace = new Workspace() }: { transport: Transport; workspace?: Workspace } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
// The stores the classic window mounts, one per transport: the areas read the same ones.
// svelte-ignore state_referenced_locally
approvalQueue(transport);
// svelte-ignore state_referenced_locally
const reviews = reviewInbox(transport);
// The open project's reviews: the list, the Needs you count and every task's changes read them.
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

// Every project opens on the Coordinator.
$effect(() => {
  void workspace.project?.id;
  untrack(() => workspace.openCoordinator());
});

const connection = new Connection();
$effect(() => untrack(() => connection.watch(transport)));
/** What takes the whole window instead of the list and centre, if anything. */
const whole = $derived(
  connection.status === "refused"
    ? "refused"
    : connection.status === "closed"
      ? "lost"
      : !workspace.project && !restoring && connection.status === "open"
        ? "start"
        : null,
);

const side = $derived(workspace.side);
let places: HTMLElement | null = null;

/** Esc closes the innermost thing of the window, unless Settings, the palette or a popover is over it. */
function onEscape(event: KeyboardEvent): void {
  if (event.code !== "Escape" || event.defaultPrevented) return;
  if (settingsWindow.open || workspace.paletteOpen || !places || places.closest("[inert]")) return;
  // TODO(P): `() => quickBox.close()` once coordinator/quick.svelte lands.
  if (escapeInnermost(workspace)) event.preventDefault();
}

$effect(() => {
  document.addEventListener("keydown", onEscape);
  const off = [registerSettingsCommands(true), registerMachineCommands(), registerShellSwitch("new")];
  return () => {
    document.removeEventListener("keydown", onEscape);
    for (const unregister of off) unregister();
  };
});
</script>

<Keybindings />
<div class="list-shell" data-testid="list-shell">
  {#if transport.remote}<LinkBanner remote={transport.remote} />{/if}
  <TopBar views={false} />
  <div class="places" inert={!!whole} bind:this={places}>
    {#if workspace.project}
      <!-- Slot L: list/List.svelte. -->
      <nav class="list island" aria-label="Tasks" data-testid="list">
        <button
          type="button"
          class="coordinator"
          aria-current={workspace.selected === "coordinator" ? "page" : undefined}
          data-testid="coordinator-row"
          onclick={() => workspace.openCoordinator()}
        >
          <span class="glyph"><Icon name="sparkles" small /></span>
          <span class="name">Coordinator</span>
        </button>
      </nav>
      <div class="centre" class:with-side={side.open && side.width === "side"}>
        <main
          class="centre-main"
          aria-label={workspace.selected === "coordinator" ? "Coordinator" : "Task"}
          data-testid="centre-place"
        >
          {#if workspace.selected === "coordinator"}
            <!-- Slot P: coordinator/Page.svelte. -->
            <h2 class="stand-in island">Coordinator</h2>
          {:else}
            <TaskCentre session={workspace.selected} />
          {/if}
        </main>
        {#if side.open}
          <!-- Slot SD: side/Side.svelte. Side sits beside the centre; Half and Full lie over the window. -->
          <aside class="side island" data-width={side.width} aria-label="Side" data-testid="side"></aside>
        {/if}
      </div>
    {/if}
  </div>
  {#if whole}
    <div class="whole"><WindowState kind={whole} wasOpen={connection.wasOpen} /></div>
  {/if}
  {#if settingsWindow.open}<Settings board />{/if}
  <Notifications board />
  <ContextMenu />
  {#if workspace.paletteOpen}<Palette />{/if}
  <!-- The window's one live region: the Needs you count, "Started …" lines, Undo lines. -->
  <Announcer />
</div>

<style>
  .list-shell {
    --list-w: 288px;
    position: relative;
    display: grid;
    grid-template-rows: auto auto minmax(0, 1fr);
    height: 100%;
    overflow: clip;
    background: var(--s0);
  }
  .list-shell > :global(header) {
    grid-row: 2;
  }
  @media (max-width: 1360px) {
    .list-shell {
      --list-w: 272px;
    }
  }
  @media (max-width: 1180px) {
    .list-shell {
      --list-w: 256px;
    }
  }
  .places {
    position: relative;
    grid-row: 3;
    display: grid;
    grid-template-columns: var(--list-w) minmax(0, 1fr);
    gap: var(--gap-island);
    min-height: 0;
    padding: 0 var(--gap-island) var(--gap-island);
  }
  .island {
    min-width: 0;
    min-height: 0;
    overflow: clip;
    background: var(--s1);
    border-radius: var(--r-lg);
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    padding: var(--sp-2);
  }
  .coordinator {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    width: 100%;
    min-height: var(--sp-12);
    padding: var(--sp-2) var(--sp-3);
    font: inherit;
    font-weight: 600;
    text-align: left;
    color: var(--text);
    background: var(--s2);
    border: 0;
    border-radius: var(--r-md);
    box-shadow: inset 0 0 0 1px var(--separator);
  }
  .coordinator:hover {
    background: var(--s3);
  }
  .coordinator[aria-current="page"] {
    background: var(--sel);
  }
  .glyph {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: var(--sp-8);
    height: var(--sp-8);
    color: var(--accent);
    background: var(--accent-soft);
    border-radius: var(--r-pill);
  }
  .centre {
    display: flex;
    gap: var(--gap-island);
    min-width: 0;
    min-height: 0;
  }
  .centre-main {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .stand-in {
    flex: 1;
    margin: 0;
    padding: var(--sp-3) var(--pad-panel);
    font-size: var(--fs-ui);
    font-weight: 600;
  }
  /* Side: the rest of the centre's island, beside a centre at its reading width. */
  .with-side .centre-main {
    flex: 0 1 calc(640px + 2 * var(--pad-panel));
  }
  .side {
    flex: 1;
    min-width: 0;
    min-height: 0;
  }
  /* Half lies over the centre, Full over the list too; nothing under it moves. */
  .side:not([data-width="side"]) {
    position: absolute;
    z-index: 1;
    inset: 0 var(--gap-island) var(--gap-island) calc(var(--list-w) + 2 * var(--gap-island));
    background: var(--s1);
    border-radius: var(--r-lg);
    box-shadow: inset 0 0 0 1px var(--separator), var(--card-shadow);
  }
  .side[data-width="full"] {
    left: var(--gap-island);
  }
  /* The selected tab or segment is a filled capsule, never an underline. */
  .places :global([role="tab"]) {
    border-bottom-color: transparent;
  }
  /* Over the list and centre, which stay as they were under it. */
  .whole {
    z-index: 2;
    grid-row: 3;
    min-height: 0;
    background: var(--s0);
  }
  @media (forced-colors: active) {
    .island {
      border: 1px solid CanvasText;
    }
  }
</style>
