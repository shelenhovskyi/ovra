<script lang="ts">
// The project's Code sheet (docs/specs/redesign-board.md, K1a and D8): the
// whole project as it is on disk. On the left Files, Search and Git (the
// existing panels, one shown at a time); on the right the editor area with
// today's tabs and split, or the diff of a changed file (K1a). Under the
// editor a drawer with the terminals and the problems, and a footer with the
// Terminal button, the file's facts, the problem count and the language
// servers (K1b). The sheet's frame draws the header and Close; this is its body.
//
// Mount it once per window and hide it while another sheet shows: it holds
// the panels' state and their commands (Mod+Shift+F, Ctrl+Shift+G and the
// like), which open the sheet through `showCode`.
import FileStatus from "../editor/FileStatus.svelte";
import ProblemCounts from "../editor/ProblemCounts.svelte";
import ProblemsDock from "../editor/ProblemsDock.svelte";
import Git from "../git/Git.svelte";
import GitDiff from "../git/GitDiff.svelte";
import LanguageServers from "../lsp/LanguageServers.svelte";
import Search from "../search/Search.svelte";
import { useOvra } from "../shell/context";
import EditorGroup from "../shell/EditorGroup.svelte";
import Icon from "../shell/Icon.svelte";
import { MIN_DOCK, MIN_WIDTH } from "../shell/layout";
import Splitter from "../shell/Splitter.svelte";
import type { SidebarView } from "../shell/workspace.svelte";
import Terminals from "../terminal/Terminals.svelte";
import Tree from "../tree/Tree.svelte";
import { codeHost } from "./host.svelte";
import { showCode } from "./show";
import { addAsk, askInto } from "./task-asks.svelte";

const { workspace } = useOvra();

/** The side's panes, in their tab order. */
const PANES: { id: SidebarView; name: string }[] = [
  { id: "files", name: "Files" },
  { id: "search", name: "Search" },
  { id: "git", name: "Git" },
];
/**
 * The pane tabs over the files: Files and Search. Git is the side's own
 * Changes tab, so it shows alone, without a row that would repeat the side's tabs.
 */
const TABBED = PANES.filter((pane) => pane.id !== "git");

/** The git diff shown instead of the open file, if it is of this project. */
const gitDiff = $derived(workspace.gitDiff?.project === workspace.project?.id ? workspace.gitDiff : null);

const tabButtons: Partial<Record<SidebarView, HTMLButtonElement>> = {};

/** Arrows move between the pane tabs and show the pane, as a tab list does. */
function onTabKeydown(event: KeyboardEvent, index: number): void {
  const step = { ArrowRight: 1, ArrowLeft: -1 }[event.code];
  const to =
    event.code === "Home"
      ? 0
      : event.code === "End"
        ? TABBED.length - 1
        : step
          ? (index + step + TABBED.length) % TABBED.length
          : null;
  const pane = to === null ? undefined : TABBED[to]?.id;
  if (!pane) return;
  event.preventDefault();
  showCode(workspace, pane);
  tabButtons[pane]?.focus();
}

/**
 * While this sheet lies over a task, Ask in this task and Mention in this
 * task go to that task: the sheet closes back to its conversation, where the
 * composer takes them.
 */
const underTask = $derived(
  workspace.place.sheet?.kind === "code" && workspace.back?.kind === "task" ? workspace.back : null,
);
$effect(() => {
  const task = underTask;
  if (!task) return;
  return askInto((what) => {
    addAsk(task.session, what);
    workspace.back = { ...task, tab: "conversation" };
    workspace.closeSheet();
  });
});

/** The two editor groups' share of the width: the left one's. */
let groups = $state(0.5);
const GROUP_HANDLE = 8;
let groupsWidth = $state(0);
const groupsRoom = $derived(Math.max(0, groupsWidth - GROUP_HANDLE));
const groupColumns = $derived(`minmax(0, ${groups}fr) ${GROUP_HANDLE}px minmax(0, ${1 - groups}fr)`);

/** The terminals show in the drawer; their panel owns the shells and its keys (Ctrl+`). */
let terminalOpen = $state(false);
let terminals = $state<ReturnType<typeof Terminals>>();
// The list layout keeps this Code hidden until asked (host.svelte.ts): it shows it when the terminal opens.
$effect(() => {
  codeHost.terminalOpen = terminalOpen;
});
$effect(() => {
  codeHost.showTerminal = async () => terminals?.show();
  codeHost.hideTerminal = () => terminals?.hide();
  return () => {
    codeHost.showTerminal = null;
    codeHost.hideTerminal = null;
  };
});
/** The side's Terminal tab: the terminals fill the place, nothing else of the Code shows. */
const terminalView = $derived(codeHost.view === "terminal");
/** Nothing open in the editor: the files take the whole place, with no empty editor under them. */
// Only beside the conversation: over the whole window the list keeps its column, so a
// file opened from it does not move the rows under the pointer.
const bare = $derived(
  workspace.side.width !== "full" && !terminalView && !gitDiff && !workspace.openPath && !workspace.other,
);
/** The drawer's height once the person dragged it; null: its share of the editor's height. */
let drawer = $state<number | null>(null);
let editorHeight = $state(0);
/** Room left for the file above the drawer, at least. */
const ABOVE_DRAWER = 120;
const drawerMax = $derived(Math.max(MIN_DOCK, editorHeight - ABOVE_DRAWER));

function resizeDrawer(height: number | null): void {
  drawer = height === null ? null : Math.round(Math.min(drawerMax, Math.max(MIN_DOCK, height)));
}

function resizeGroups(width: number): void {
  if (groupsRoom <= 0) return;
  groups = Math.min(Math.max(width, MIN_WIDTH), groupsRoom - MIN_WIDTH) / groupsRoom;
}
</script>

<div class="code" class:terminal-view={terminalView} class:bare data-testid="code-sheet">
  <section class="side" aria-label="Project files, search and git">
    <div class="side-head" hidden={workspace.sidebar === "git"}>
      <div class="panes" role="tablist" aria-label="Code panes">
        {#each TABBED as pane, index (pane.id)}
          {@const selected = workspace.sidebar === pane.id}
          <button
            type="button"
            role="tab"
            id="code-pane-tab-{pane.id}"
            aria-selected={selected}
            aria-controls="code-pane-{pane.id}"
            tabindex={selected ? 0 : -1}
            bind:this={tabButtons[pane.id]}
            onclick={() => showCode(workspace, pane.id)}
            onkeydown={(event) => onTabKeydown(event, index)}>{pane.name}</button
          >
        {/each}
      </div>
    </div>
    <!-- All three stay mounted: they keep their state and own their commands. -->
    {#each PANES as pane (pane.id)}
      <div
        class="pane"
        role="tabpanel"
        id="code-pane-{pane.id}"
        aria-labelledby="code-pane-tab-{pane.id}"
        data-scroll-fallback
        hidden={workspace.sidebar !== pane.id}
      >
        {#if pane.id === "files"}<Tree />{:else if pane.id === "search"}<Search />{:else}<Git />{/if}
      </div>
    {/each}
  </section>
  <section class="editor" aria-label="Editor" bind:clientHeight={editorHeight}>
    <div class="tab-row" class:split={!!workspace.other} style:--groups={groupColumns}>
      <div class="tab-strip"><EditorGroup group={0} part="tabs" /></div>
      {#if workspace.other}
        <span aria-hidden="true"></span>
        <div class="tab-strip"><EditorGroup group={1} part="tabs" /></div>
      {/if}
    </div>
    <!-- The selected tab: a git diff, or the open file, which stays mounted under the diff. -->
    <div
      class="view"
      id="ovra-tabpanel"
      role="tabpanel"
      tabindex="-1"
      aria-label={gitDiff ? `Diff of ${gitDiff.path}` : (workspace.openPath ?? "No file open")}
    >
      <!-- An each block keeps the closing diff's target: an if block would hand it null while it unmounts. -->
      {#each gitDiff ? [gitDiff] : [] as target (target)}
        <GitDiff {target} />
      {/each}
      <div
        class="file"
        class:split={!!workspace.other}
        hidden={!!gitDiff}
        style:--groups={groupColumns}
        bind:clientWidth={groupsWidth}
      >
        <EditorGroup group={0} part="file" />
        {#if workspace.other}
          <div class="group-handle">
            <Splitter
              label="Resize editor groups"
              width={Math.round(groups * groupsRoom)}
              max={Math.max(MIN_WIDTH, groupsRoom - MIN_WIDTH)}
              edge="left"
              onresize={resizeGroups}
              onreset={() => (groups = 0.5)}
            />
          </div>
          <EditorGroup group={1} part="file" />
        {/if}
      </div>
    </div>
    <!-- The drawer: the terminals and, beside them, the problems; it takes no room while both are hidden. -->
    <div class="drawer" style:flex-basis={drawer === null || terminalView ? undefined : `${Math.min(drawer, drawerMax)}px`}>
      <div class="drawer-handle">
        <Splitter
          label="Resize the terminal drawer"
          width={drawer ?? MIN_DOCK}
          min={MIN_DOCK}
          max={drawerMax}
          edge="bottom"
          onresize={resizeDrawer}
          onreset={() => resizeDrawer(null)}
        />
      </div>
      <Terminals bind:this={terminals} bind:open={terminalOpen} />
      <ProblemsDock />
    </div>
    <div class="foot" data-testid="code-footer">
      <button
        type="button"
        class="btn quiet sm"
        title="The project's terminal (Ctrl+`)"
        onclick={() => workspace.setSide({ open: true, tab: "terminal", scope: "project" })}
        ><Icon name="terminal" small />Terminal</button
      >
      <span class="spacer"></span>
      <ProblemCounts />
      <!-- The open file's facts, while it is what the editor shows. -->
      {#if !gitDiff}<FileStatus />{/if}
      <LanguageServers />
    </div>
  </section>
</div>

<style>
  /* The terminals live on the side's Terminal tab only: there they fill the
     place alone; under the files and the editor they never show. */
  .code:not(.terminal-view) .drawer :global(.terminals),
  .code:not(.terminal-view) .drawer:not(:has(> :global(.problems-dock:not([hidden])))) {
    display: none;
  }
  .terminal-view {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
  }
  .terminal-view > .side,
  .terminal-view .tab-row,
  .terminal-view .view,
  .terminal-view .drawer-handle,
  .terminal-view .foot,
  .terminal-view .drawer :global(.problems-dock) {
    display: none;
  }
  .terminal-view .drawer {
    flex: 1 1 auto;
    border-top: 0;
  }
  /* The terminals take the drawer's whole width here (their own 40% is for a drawer they share). */
  .terminal-view .drawer :global(.terminals) {
    flex: 1 1 auto;
    min-width: 0;
  }
  /* Nothing open: the files, search or git fill the place; the editor's empty welcome stays hidden. */
  .code.bare {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
  }
  .bare > .editor {
    display: none;
  }
  .bare > .side {
    border: 0;
  }
  .side-head[hidden] {
    display: none;
  }
  .code {
    flex: 1;
    display: grid;
    grid-template-columns: minmax(220px, 280px) minmax(0, 1fr);
    height: 100%;
    min-height: 0;
    overflow: hidden;
  }
  .side {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--s1);
    border-right: 1px solid var(--separator);
  }
  /* In a narrow place (the list layout's side at Side width) the panes sit above the editor, not beside it. */
  @container code-place (max-width: 640px) {
    .code {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: minmax(0, 2fr) minmax(0, 3fr);
    }
    .side {
      border-right: 0;
      border-bottom: 1px solid var(--separator);
    }
  }
  .side-head {
    flex: none;
    padding: var(--sp-2) var(--sp-2) var(--sp-1);
  }
  .panes {
    display: flex;
    gap: var(--sp-1);
  }
  .panes button {
    flex: 1;
    height: var(--ctl-sm);
    padding: 0 var(--sp-3);
    font: inherit;
    font-size: var(--fs-ui);
    color: var(--text-2);
    background: none;
    border: 0;
    border-radius: var(--r-control);
  }
  .panes button:hover {
    color: var(--text);
    background: var(--btn-h);
  }
  .panes button[aria-selected="true"] {
    font-weight: 600;
    color: var(--text);
    background: var(--btn);
  }
  .pane {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .pane[hidden] {
    display: none;
  }
  .editor {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .tab-row {
    display: flex;
    flex: none;
    align-items: flex-end;
    min-width: 0;
    background: var(--s1);
  }
  .tab-strip {
    flex: 0 1 auto;
    min-width: 0;
  }
  .tab-row.split {
    display: grid;
    grid-template-columns: var(--groups);
  }
  .view {
    flex: 1;
    min-height: 0;
  }
  .view:focus {
    outline: none;
  }
  .file {
    height: 100%;
  }
  .file[hidden] {
    display: none;
  }
  .file.split {
    display: grid;
    grid-template-columns: var(--groups);
  }
  .group-handle {
    background: var(--s2);
  }
  .drawer {
    position: relative;
    display: flex;
    flex: 0 0 40%;
    min-height: 120px;
    background: var(--s1);
    border-top: 1px solid var(--separator);
  }
  .drawer > :global(section:not([hidden]) ~ section:not([hidden])) {
    border-left: 1px solid var(--separator);
  }
  .drawer:not(:has(> section:not([hidden]))) {
    display: none;
  }
  /* Centred on the drawer's top hairline. */
  .drawer-handle {
    position: absolute;
    inset: calc(-1 * var(--sp-1)) 0 auto;
    z-index: 1;
    height: var(--sp-2);
  }
  .foot {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--gap-ctl);
    min-width: 0;
    height: var(--ctl-lg);
    padding: 0 var(--sp-2);
    font-size: var(--fs-ui);
    color: var(--text-2);
    background: var(--s1);
    border-top: 1px solid var(--separator);
  }
  .spacer {
    flex: 1;
  }
</style>
