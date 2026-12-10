<script lang="ts">
// The window's top bar (docs/specs/redesign-board.md, 2.2): the project and
// its menu, its git branch, the "Needs you" count (only when something waits), "N running"
// (only while something runs), "Search or run",
// and Settings. It is always there, over the list and the centre. When
// the window narrows, the branch gives way first, then the project name, then the search
// field. Then words fold to icons step by step, measured (`fold`), so nothing
// lies over anything at any width or with any count. In the desktop app on macOS
// it is the title bar itself: the traffic lights sit on its left and its
// empty space drags the window.

import ComputerWord from "../computer/ComputerWord.svelte";
import { listCommands } from "../keys/commands";
import { formatShortcut, inBrowserTab, isApple, liveKeys } from "../keys/shortcut";
import RemoteChip from "../machines/RemoteChip.svelte";
import NeedsButton from "../needs/NeedsButton.svelte";
import PairingPrompt from "../remote/PairingPrompt.svelte";
import RunningButton from "../running/RunningButton.svelte";
import { settingsWindow } from "../settings/window.svelte";
import UpdateButton from "../update/UpdateButton.svelte";
import BranchButton from "./BranchButton.svelte";
import { useOvra } from "./context";
import Icon from "./Icon.svelte";
import LayoutButtons from "./LayoutButtons.svelte";
import { listDrawer } from "./list-drawer.svelte";
import ProjectSwitcher from "./ProjectSwitcher.svelte";
import { hush, warmTips } from "./tips";

// Mod+K: files, commands and tasks.
const SEARCH = "palette.search";

const { transport, workspace } = useOvra();

/** The live shortcut of "Search or run", read once the commands are registered. */
let searchKeys = $state<string | undefined>();
$effect(() => {
  void workspace.project;
  const keys = listCommands().find((c) => c.id === SEARCH)?.keys;
  searchKeys = keys ? liveKeys(keys, inBrowserTab()) : undefined;
});

/** The top bar folds its words step by step until it fits (`.bar[data-fold~=N]` below). */
const FOLDS = 7;
/** What the project's name keeps of itself before a word folds (all of a shorter name). */
const NAME_MIN = 72;
let bar = $state<HTMLElement>();
/** The steps taken ("1 2 3"), also in the template: without it Svelte drops the `data-fold` rules as unused. */
let folded = $state("");

/** Measured, not guessed: counts, dots, the traffic lights and zoom all change what fits. */
function fold(el: HTMLElement): void {
  const lead = el.querySelector<HTMLElement>(".lead");
  const trail = el.querySelector<HTMLElement>(".trail");
  if (!lead || !trail) return;
  const fits = (): boolean => {
    const box = el.getBoundingClientRect();
    const room = lead.getBoundingClientRect().right;
    // Children only: an open menu below the bar is wider than its button and never counts.
    const ends = [...lead.children].map((child) => child.getBoundingClientRect().right);
    const name = lead.querySelector<HTMLElement>(".switcher .label");
    let named = true;
    if (name) {
      // The whole name's width, however it is cut on the way down (a test page without layout has no ranges' boxes).
      const range = document.createRange();
      range.selectNodeContents(name);
      const whole =
        typeof range.getBoundingClientRect === "function" ? range.getBoundingClientRect().width : name.scrollWidth;
      named = name.clientWidth + 0.5 >= Math.min(whole, NAME_MIN);
    }
    // The trail keeps the bar's own inset at its end.
    const end = box.right - Number.parseFloat(getComputedStyle(el).paddingRight);
    return Math.max(0, ...ends) <= room + 0.5 && trail.getBoundingClientRect().right <= end + 0.5 && named;
  };
  for (let step = 0; step <= FOLDS; step++) {
    el.dataset.fold = Array.from({ length: step }, (_, i) => i + 1).join(" ");
    if (fits()) break;
  }
  folded = el.dataset.fold ?? "";
}

$effect(() => {
  const el = bar;
  if (!el) return;
  const refit = () => fold(el);
  const sized = new ResizeObserver(refit);
  sized.observe(el);
  // A count, a new button or a longer name changes what fits as much as the window does.
  // Not for what changes inside an open list (its clock, its rows): that list lies below the bar.
  const changed = new MutationObserver((records) => {
    const inList = (node: Node) => (node instanceof Element ? node : node.parentElement)?.closest("[role=dialog]");
    if (!records.every((record) => inList(record.target))) refit();
  });
  changed.observe(el, { childList: true, subtree: true, characterData: true });
  refit();
  // A web font that arrives late widens the words without a resize.
  void document.fonts?.ready.then(refit);
  return () => {
    sized.disconnect();
    changed.disconnect();
  };
});

function search(): void {
  void listCommands()
    .find((c) => c.id === SEARCH)
    ?.run();
}
</script>

<!-- The press only hides a tooltip; the buttons inside do the work. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<header class="bar" data-tauri-drag-region data-testid="top-bar" onpointerdown={hush} {@attach warmTips} bind:this={bar} data-fold={folded}>
  <div class="lead" data-tauri-drag-region>
    <h1 class="visually-hidden">Ovra</h1>
    {#if workspace.project}
      <!-- Only in a narrow window (list-drawer.svelte.ts): the task list lies in a drawer. -->
      <button
        type="button"
        class="btn quiet sm tasks"
        data-testid="list-drawer-button"
        aria-expanded={listDrawer.open}
        aria-controls="task-list-drawer"
        onclick={() => listDrawer.toggle()}><Icon name="panel-left" small /><span class="word">Tasks</span></button
      >
    {/if}
    {#if transport.remote}<RemoteChip remote={transport.remote} />{/if}
    {#if workspace.project}
      <ProjectSwitcher project={workspace.project} />
      <BranchButton project={workspace.project} />
    {/if}
    <!-- Early in Tab order: what waits is at most a few stops from the top. -->
    <NeedsButton />
    <RunningButton />
    <ComputerWord />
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
    <PairingPrompt />
    <UpdateButton />
    {#if workspace.project}<LayoutButtons />{/if}
    <button
      type="button"
      class="btn quiet sm settings"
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
  /* The project name and its branch give way; the Needs you count beside them does not. */
  .lead > :global(.switcher) {
    flex: 0 1 auto;
    min-width: 0;
  }
  .lead > :global(*:not(.switcher, .branch)) {
    flex: none;
  }
  /* Kept in step with DRAWER_BELOW (list-drawer.svelte.ts). */
  .tasks {
    display: none;
  }
  @media (max-width: 760px) {
    .tasks {
      display: inline-flex;
    }
  }
  .trail {
    justify-content: flex-end;
    gap: var(--btn-gap);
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
   * Folding (`fold` above), one step at a time while the bar does not fit:
   * 1. "N running" keeps its dot and count; phone access its icon.
   * 2. Search and Settings fold to their icons (200% zoom on a laptop, A11Y-14).
   * 3. Needs you keeps its dots and count.
   * 4. The task list's button keeps its icon.
   * 5. What the branch has not done yet shortens to "N to do".
   * 6. The branch leaves the bar (the side's Git tab still has it, and what waits).
   * 7. Needs you without dots keeps an icon and its count (its tooltip says the words).
   * The project's name keeps a few letters throughout. Folded words stay for screen readers.
   */
  .bar[data-fold~="1"] :global(:is(.running, .indicator) .word),
  .bar[data-fold~="2"] :is(.search .label, .search kbd, .settings .word),
  .bar[data-fold~="3"] :global(.needs.dotted .word),
  .bar[data-fold~="7"] :global(.needs .word),
  .bar[data-fold~="4"] .tasks .word {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .bar[data-fold~="5"] :global(.branch .long),
  .bar[data-fold~="6"] .lead > :global(.branch) {
    display: none;
  }
  .bar[data-fold~="5"] :global(.branch .short) {
    display: inline;
  }
  .bar[data-fold~="1"] :global(.indicator > svg) {
    display: block;
  }
  .bar[data-fold~="7"] :global(.needs .glyph) {
    display: inline-flex;
  }
  /* Needs you's tooltip only once its words have folded; it ends where the button does, so it never widens it. */
  .bar :global(.needs.tip::after) {
    left: auto;
    right: 0;
  }
  .bar:not([data-fold~="3"]) :global(.needs.dotted.tip::after),
  .bar:not([data-fold~="7"]) :global(.needs:not(.dotted).tip::after) {
    display: none;
  }
  .bar[data-fold~="2"] {
    grid-template-columns: minmax(0, 1fr) auto max-content;
  }
  .bar[data-fold~="2"] .search {
    width: var(--ctl);
    justify-content: center;
    padding: 0;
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
