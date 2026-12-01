<script lang="ts">
// The window's top row, in three groups (docs/design/components.md): the
// sidebar toggle, project and branch; a search field that opens the palette;
// the one "N needs you" count, Tasks | Code and Reviews.
// Tasks has the same bar without what only Code has (the sidebar toggle and
// the branch). The start screen keeps only the Ovra mark and Settings, which every
// screen has in the same place. What the More menu held is in the palette, the app
// menu and the rail. In the desktop app on macOS it is the title bar itself
// (`data-chrome="overlay"` on the root, set by the app): the traffic lights
// sit on its left and its empty space drags the window.

import BrowserButton from "../browser/BrowserButton.svelte";
import { sessionBrowsers } from "../browser/browser.svelte";
import { focusMode } from "../focus/mode.svelte";
import ViewSwitch from "../focus/ViewSwitch.svelte";
import InboxButton from "../inbox/InboxButton.svelte";
import type { ReviewInbox } from "../inbox/reviews.svelte";
import { listCommands } from "../keys/commands";
import { formatShortcut, inBrowserTab, isApple, liveKeys } from "../keys/shortcut";
import RemoteChip from "../machines/RemoteChip.svelte";
import { settingsWindow } from "../settings/window.svelte";
import { useOvra } from "./context";
import Icon from "./Icon.svelte";
import type { Layout, Panel } from "./layout.svelte";
import ProjectSwitcher from "./ProjectSwitcher.svelte";
import { hush, warmTips } from "./tips";

let {
  layout,
  shown,
  approvals,
  toggle,
  showApprovals,
  inbox,
}: {
  layout: Layout;
  /** The shell's review inbox: the Reviews button counts what waits. */
  inbox: ReviewInbox;
  /** Whether the rail's panel is on screen. */
  shown: { side: boolean };
  /** Permission requests that wait for a person. */
  approvals: number;
  toggle: (panel: Panel) => void;
  showApprovals: () => void;
} = $props();

// Mod+K: "Search or run", files and commands.
const SEARCH = "palette.search";
// Tasks | Code (docs/specs/tasks-window.md): shown by name, so people find it.
const VIEW = "view.switch";
// Code shows code: Agents has no button here, only its command (docs/specs/tasks-window.md).
const SIDE = { name: "Sidebar", command: "layout.toggle_side" };

const { transport, workspace } = useOvra();
/** Tasks shows: no files or Agents column to toggle there. */
const tasks = $derived(focusMode.on && !!workspace.project);
const browsers = sessionBrowsers(transport);

/**
 * The one count of what waits for the person (docs/glossary.md, "Needs
 * you"): permission requests, reviews and the agent browser's asks. A press
 * goes to the most urgent: a request first, since an agent waits on it.
 */
const needsYou = $derived(approvals + inbox.waiting.length + browsers.asks.length);

function goToNeeds(): void {
  if (approvals > 0) showApprovals();
  else if (browsers.asks.length > 0 && !browsers.shown) run("browser.toggle");
  else if (inbox.waiting.length > 0) run("inbox.toggle");
}

let branch = $state<string | null>(null);
/** The live shortcut of each command, read once the panels registered theirs. */
let keys = $state<Record<string, string>>({});

$effect(() => {
  void workspace.project;
  const live: Record<string, string> = {};
  for (const command of listCommands()) if (command.keys) live[command.id] = liveKeys(command.keys, inBrowserTab());
  keys = live;
});

// The branch of the open project, again whenever git says something changed.
$effect(() => {
  const project = workspace.project?.id;
  branch = null;
  if (!project) return;
  let latest = 0;
  const load = () => {
    const mine = ++latest;
    transport
      .call({ method: "git.status", params: { project } })
      .then((reply) => {
        if (mine === latest) branch = reply.type === "git.status" ? reply.data.branch : null;
      })
      .catch(() => {
        // Not a git repository, or the core is gone: no branch to show.
        if (mine === latest) branch = null;
      });
  };
  load();
  const off = transport.onEvent((event) => {
    if (event.type === "fs.git_changed" && event.data.project === project) load();
  });
  return () => {
    latest = -1;
    off();
  };
});

function run(id: string): void {
  void listCommands()
    .find((c) => c.id === id)
    ?.run();
}

/** The branch menu is the Git panel's: show the panel, then the menu. */
function switchBranch(): void {
  if (!shown.side) toggle("side");
  run("git.switch_branch");
}

function tip(): string {
  const key = keys[SIDE.command];
  const shortcut = key ? ` ${formatShortcut(key, isApple())}` : "";
  return `${shown.side ? "Hide" : "Show"} ${SIDE.name}${shortcut}`;
}
</script>


<!-- The press only hides a tooltip; the buttons inside do the work. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<header class="title" data-tauri-drag-region data-view={tasks ? "tasks" : "code"} onpointerdown={hush} {@attach warmTips}>
  <div class="lead" data-tauri-drag-region>
    <h1 class="mark" class:visually-hidden={!!workspace.project}>
      <svg viewBox="0 0 24 24" aria-hidden="true" focusable="false">
        <circle class="ring" cx="12" cy="12" r="7.5" />
        <circle class="dot" cx="12" cy="12" r="2.2" />
      </svg>
      <span class="visually-hidden">Ovra</span>
    </h1>
    {#if transport.remote}<RemoteChip remote={transport.remote} />{/if}
    {#if workspace.project}
      {#if !tasks}
        <button
          type="button"
          class="tool tip"
          data-tip={tip()}
          aria-label={SIDE.name}
          aria-pressed={shown.side}
          onclick={() => toggle("side")}><Icon name={layout.left === "side" ? "panel-left" : "panel-right"} /></button
        >
      {/if}
      <ProjectSwitcher project={workspace.project} />
      {#if branch && !tasks}
        <button type="button" class="branch tip" data-tip="Switch branch" onclick={switchBranch}
          ><Icon name="branch" small /><span class="name">{branch}</span><span class="visually-hidden">
            (switch branch)</span
          ></button
        >
      {/if}
    {/if}
  </div>
  {#if workspace.project}
    <button type="button" class="search" data-testid="search-field" aria-keyshortcuts={keys[SEARCH]} onclick={() => run(SEARCH)}>
      <Icon name="search" small />
      <span class="label">Search or run</span>
      {#if keys[SEARCH]}<kbd aria-hidden="true">{formatShortcut(keys[SEARCH], isApple())}</kbd>{/if}
    </button>
  {:else}
    <span data-tauri-drag-region></span>
  {/if}
  <div class="trail" data-tauri-drag-region>
    {#if needsYou > 0}
      <button type="button" class="needs-you" data-testid="needs-you" onclick={goToNeeds}>{needsYou} needs you</button>
    {/if}
    {#if workspace.project}
      <ViewSwitch run={() => run(VIEW)} />
      <InboxButton {inbox} />
    {/if}
    <!-- Settings in the same place on every screen; the rail has no gear of its own. -->
    <button
      type="button"
      class="tool tip"
      data-tip="Settings"
      aria-label="Settings"
      data-testid="open-settings"
      aria-pressed={settingsWindow.open}
      onclick={() => settingsWindow.toggle()}><Icon name="settings" /></button
    >
  </div>
  <!-- Opened from the palette, its shortcut, or the "needs you" count when the browser asks. -->
  <BrowserButton trigger={false} />
</header>

<style>
  /* Three columns keep the search field in the middle of the window. The
     buttons on the right never shrink: when the window narrows, the search
     field and the project name give way, so nothing sits on top of them. */
  .title {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 360px) minmax(max-content, 1fr);
    align-items: center;
    gap: var(--sp-4);
    min-width: 0;
    height: 100%;
    padding: 0 var(--sp-2) 0 calc((var(--rail-w) - var(--ctl)) / 2);
    user-select: none;
  }
  /* The desktop app's overlay title bar: room for the window's traffic lights.
     Their position is in app/tauri.conf.json. tao moves only the buttons'
     container, so y is not their centre: measured on a Retina Mac, y = 22
     put the buttons' middle 19.75 pt from the window's top, so y = 28 puts
     it near 26. The bar is 52 px tall there (Shell's --title-h, as the
     board's top bar), so its middle is 26 px down and the lights, icons and
     names share one line. Change both together. */
  :global([data-chrome="overlay"]) .title {
    padding-left: 80px;
  }
  .mark {
    display: flex;
    margin: 0 0 0 var(--sp-1);
  }
  .mark svg {
    width: 18px;
    height: 18px;
  }
  .ring {
    fill: none;
    stroke: var(--accent);
    stroke-width: 2.4;
  }
  .dot {
    fill: var(--text);
  }
  .lead,
  .trail {
    display: flex;
    align-items: center;
    align-self: stretch;
    gap: var(--gap-ctl);
    min-width: 0;
  }
  .trail {
    justify-content: flex-end;
    gap: var(--btn-gap);
  }
  /* Title-bar items, Reviews' included (it carries the rail's class):
     borderless 28 px squares. */
  .tool,
  .trail :global(.rail-button) {
    position: relative;
    display: grid;
    flex: none;
    place-items: center;
    width: var(--ctl);
    height: var(--ctl);
    padding: 0;
    color: var(--text-2);
    background: none;
    border: 0;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  .tool:hover,
  .trail :global(.rail-button:hover),
  .trail :global(.rail-button[aria-expanded="true"]) {
    color: var(--text);
    background: var(--s3);
  }
  .tool[aria-pressed="false"] {
    color: var(--text-3);
  }
  .trail :global(.rail-badge) {
    position: absolute;
    top: -3px;
    right: -5px;
    min-width: 16px;
    height: 16px;
    padding: 0 var(--sp-1);
    font: 600 12px / 16px var(--font);
    text-align: center;
    color: var(--accent-ink);
    background: var(--accent);
    border-radius: 8px;
  }
  .needs-you {
    height: var(--ctl-sm);
    padding: 0 var(--sp-3);
    font: 500 var(--fs-ui) var(--font);
    color: var(--warn);
    background: var(--warn-soft);
    border: 0;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  .needs-you:hover {
    filter: brightness(1.1);
  }
  /* Tooltips below the button, after a short hover or on keyboard focus; a press hides it. */
  .title :global(.tip::after) {
    content: attr(data-tip);
    position: absolute;
    top: calc(100% + 6px);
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
  .lead :global(.tip::after) {
    left: 0;
  }
  .trail :global(.tip::after) {
    right: 0;
  }
  .title :global(.tip:hover::after) {
    opacity: 1;
    transition-delay: 0.6s;
  }
  .title:global([data-warm]) :global(.tip:hover::after) {
    transition-delay: 0s;
  }
  .title :global(.tip:focus-visible::after) {
    opacity: 1;
  }
  .title :global(.tip[data-hush]::after) {
    opacity: 0;
    transition: none;
  }
  .branch {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
    height: var(--ctl);
    padding: 0 var(--sp-2);
    color: var(--text-2);
    background: none;
    border: 0;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  .branch:hover {
    color: var(--text);
    background: var(--s3);
  }
  .branch .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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
    padding: 2px var(--sp-2);
    font: 500 12px / 1 var(--font);
    color: var(--text-2);
    background: var(--s3);
    border-radius: 5px;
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
    .title :global(.tip::after) {
      transition: none;
    }
  }
  @media (forced-colors: active) {
    .search {
      border: 1px solid ButtonText;
    }
    .tool[aria-pressed="true"] {
      outline: 2px solid Highlight;
      outline-offset: -2px;
    }
  }
</style>
