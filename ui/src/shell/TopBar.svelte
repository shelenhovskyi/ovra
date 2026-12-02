<script lang="ts">
// The board's top bar (docs/specs/redesign-board.md, 2.2): the project and
// its menu, the "Needs you" count and the access chip, "Search or run",
// Code and Settings. It is always there, over the board and the sheet. When
// the window narrows, the project name gives way first, then the search
// field; the buttons on the right never shrink. In the desktop app on macOS
// it is the title bar itself: the traffic lights sit on its left and its
// empty space drags the window.
import NewTasksChip from "../access/NewTasksChip.svelte";
import { showBoard, showCode, shownView } from "../code/show";
import { registerBoardCommand } from "../keys/board-commands";
import { listCommands } from "../keys/commands";
import { formatShortcut, inBrowserTab, isApple, liveKeys } from "../keys/shortcut";
import RemoteChip from "../machines/RemoteChip.svelte";
import NeedsButton from "../needs/NeedsButton.svelte";
import PairingPrompt from "../remote/PairingPrompt.svelte";
import { settingsWindow } from "../settings/window.svelte";
import { useOvra } from "./context";
import Icon from "./Icon.svelte";
import ProjectSwitcher from "./ProjectSwitcher.svelte";
import { hush, warmTips } from "./tips";

// Mod+K: files, commands and tasks.
const SEARCH = "palette.search";

/** `views`: the board's Board | Both | Code switch; the list layout has none (redesign-list.md, W). */
const { views = true }: { views?: boolean } = $props();
const { transport, workspace } = useOvra();

/** The live shortcut of "Search or run", read once the commands are registered. */
let searchKeys = $state<string | undefined>();
$effect(() => {
  void workspace.project;
  const keys = listCommands().find((c) => c.id === SEARCH)?.keys;
  searchKeys = keys ? liveKeys(keys, inBrowserTab()) : undefined;
});

/** Board | Both | Code: the board, Code beside it, or Code over the whole window. */
const view = $derived(shownView(workspace));
const boardKeys = formatShortcut(liveKeys("Mod+B", inBrowserTab()), isApple());
$effect(() => {
  if (!views) return;
  return registerBoardCommand("view.board_or_code", () => {
    // Between the board and Code as last chosen (beside it or the whole window).
    if (workspace.place.sheet?.kind === "code") showBoard(workspace);
    else showCode(workspace);
  });
});

function search(): void {
  void listCommands()
    .find((c) => c.id === SEARCH)
    ?.run();
}
</script>

<!-- The press only hides a tooltip; the buttons inside do the work. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<header class="bar" data-tauri-drag-region data-testid="top-bar" onpointerdown={hush} {@attach warmTips}>
  <div class="lead" data-tauri-drag-region>
    <h1 class="visually-hidden">Ovra</h1>
    {#if transport.remote}<RemoteChip remote={transport.remote} />{/if}
    {#if workspace.project}<ProjectSwitcher project={workspace.project} />{/if}
    <!-- Early in Tab order: what waits is at most a few stops from the top. -->
    <NeedsButton />
  </div>
  {#if workspace.project}
    <button type="button" class="search" data-testid="search-field" aria-keyshortcuts={searchKeys} onclick={search}>
      <Icon name="search" small />
      <span class="label">Search or run</span>
      {#if searchKeys}<kbd aria-hidden="true">{formatShortcut(searchKeys, isApple())}</kbd>{/if}
    </button>
  {:else}
    <span data-tauri-drag-region></span>
  {/if}
  <div class="trail" data-tauri-drag-region>
    {#if workspace.project}<NewTasksChip project={workspace.project} />{/if}
    <PairingPrompt />
    {#if workspace.project && views}
      <!-- One place, one key (Mod+B): the board, Code beside it, or Code as a page. -->
      <span class="switch" role="group" aria-label="Board or Code" title="Board or Code ({boardKeys})">
        <button
          type="button"
          class="btn quiet sm"
          aria-pressed={view === "board"}
          data-testid="show-board"
          onclick={() => showBoard(workspace)}>Board</button
        ><button
          type="button"
          class="btn quiet sm"
          aria-pressed={view === "both"}
          data-testid="show-both"
          onclick={() => showCode(workspace, undefined, false)}>Both</button
        ><button
          type="button"
          class="btn quiet sm"
          aria-pressed={view === "code"}
          data-testid="open-code"
          onclick={() => showCode(workspace, undefined, true)}>Code</button
        >
      </span>
    {/if}
    <button
      type="button"
      class="btn quiet sm"
      data-testid="open-settings"
      aria-pressed={settingsWindow.open}
      onclick={() => settingsWindow.toggle()}><Icon name="settings" small /><span class="word">Settings</span></button
    >
  </div>
</header>

<style>
  /* Three columns keep the search field in the middle of the window. */
  .bar {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 360px) minmax(max-content, 1fr);
    align-items: center;
    gap: var(--gap-group);
    min-width: 0;
    height: var(--sp-12);
    padding-inline: var(--gap-island);
    user-select: none;
  }
  /* The desktop app's overlay title bar (see TitleBar): 52 px, as tall as a
     macOS unified toolbar. The traffic lights sit at x 18 and, from
     app/tauri.conf.json's y = 28, with their middle about 26 px from the top,
     the bar's middle. The controls start 20 px after the last light (it ends
     near x 70), the gap macOS leaves before a toolbar item. */
  :global([data-chrome="overlay"]) .bar {
    height: calc(var(--sp-12) + var(--sp-1));
    padding-left: calc(var(--sp-16) + var(--sp-6) + var(--sp-1));
  }
  .lead,
  .trail {
    display: flex;
    align-items: center;
    align-self: stretch;
    gap: var(--gap-ctl);
    min-width: 0;
  }
  /* The project name gives way; the Needs you count beside it does not. */
  .lead > :global(.switcher) {
    flex: 0 1 auto;
    min-width: 0;
  }
  .lead > :global(*:not(.switcher)) {
    flex: none;
  }
  .trail {
    justify-content: flex-end;
    gap: var(--btn-gap);
  }
  /* Board | Code: two quiet words on one track, the shown one pressed. */
  .switch {
    display: inline-flex;
    gap: var(--sp-1);
    padding: 2px;
    background: var(--s1);
    border-radius: var(--r-pill);
  }
  .switch .btn {
    height: calc(var(--ctl-sm) - 4px);
  }
  .search {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
    height: var(--ctl);
    padding: 0 var(--sp-2) 0 var(--sp-3);
    font: inherit;
    color: var(--text-2);
    background: var(--s1);
    border: 0;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  .search:hover {
    color: var(--text);
    background: var(--s3);
  }
  .label {
    flex: 1;
    overflow: hidden;
    text-align: left;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  kbd {
    padding: var(--sp-1) var(--sp-2);
    font: 500 var(--fs-ui) / 1 var(--font);
    color: var(--text-2);
    background: var(--s3);
    border-radius: var(--r-xs);
  }
  /* The project's tooltip (its folder), below it, after a short hover or on keyboard focus. */
  .bar :global(.tip::after) {
    content: attr(data-tip);
    position: absolute;
    top: calc(100% + var(--sp-1));
    left: 0;
    z-index: 50;
    padding: var(--sp-1) var(--sp-3);
    font: 400 var(--fs-ui) var(--font);
    white-space: nowrap;
    color: var(--text);
    background: var(--s4);
    border-radius: var(--r-control);
    box-shadow: var(--card-shadow);
    opacity: 0;
    pointer-events: none;
    transition: opacity 0.12s;
  }
  .bar :global(.tip:hover::after) {
    opacity: 1;
    transition-delay: 0.6s;
  }
  .bar:global([data-warm]) :global(.tip:hover::after) {
    transition-delay: 0s;
  }
  .bar :global(.tip:focus-visible::after) {
    opacity: 1;
  }
  .bar :global(.tip[data-hush]::after) {
    opacity: 0;
    transition: none;
  }
  /*
   * Narrow (200% zoom on a laptop): the search and Settings fold to their
   * icons, so the project's name and the Needs you count keep their place
   * instead of lying under each other (A11Y-14). Their names stay for
   * screen readers.
   */
  @media (max-width: 760px) {
    .bar {
      grid-template-columns: minmax(0, 1fr) auto max-content;
    }
    .search .label,
    .search kbd,
    .word {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }
    .search {
      width: var(--ctl);
      justify-content: center;
      padding: 0;
    }
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  @media (prefers-reduced-motion: reduce) {
    .bar :global(.tip::after) {
      transition: none;
    }
  }
  @media (forced-colors: active) {
    .search {
      border: 1px solid ButtonText;
    }
  }
</style>
