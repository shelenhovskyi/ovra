<script lang="ts">
// The project's Code sheet (docs/specs/redesign-board.md, K1a and D8): the
// whole project as it is on disk. On the left Files, Search and Git (the
// existing panels, one shown at a time); on the right the editor area with
// today's tabs and split, or the diff of a changed file (K1a). Under the
// editor a drawer with the terminals and the problems, and a footer with
// the file's facts, the problem count and the language servers (K1b); the
// terminal has its own place on the side's rail.
// Files and Search share one place: the files' Search button opens Search, whose Files button goes back. The sheet's frame draws the header and Close; this is its body.
//
// Mount it once per window and hide it while another sheet shows: it holds
// the panels' state and their commands (Mod+Shift+F, Ctrl+Shift+G and the
// like), which open the sheet through `showCode`.
import { untrack } from "svelte";
import FileStatus from "../editor/FileStatus.svelte";
import { closeOtherTabs } from "../editor/open-files.svelte";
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
import { panes, setStacked, setWide, wideWidth } from "./panes-split.svelte";
import { showCode } from "./show";
import { addAsk, askInto } from "./task-asks.svelte";

const { workspace } = useOvra();

/** The side's panes, in their tab order. */
const PANES: { id: SidebarView; name: string }[] = [
  { id: "files", name: "Files" },
  { id: "search", name: "Search" },
  { id: "git", name: "Git" },
];
/** The git diff shown instead of the open file, if it is of this project. */
const gitDiff = $derived(workspace.gitDiff?.project === workspace.project?.id ? workspace.gitDiff : null);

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
let codeWidth = $state(0);
/** Narrow: the files sit above the editor. */
const stacked = $derived(codeWidth > 0 && codeWidth <= 640);
/** Nothing open in the editor: the files take the whole place, with no empty editor under them. */
// Only beside the conversation: over the whole window the list keeps its column, so a
// file opened from it does not move the rows under the pointer.
// Git never has the open file under or beside it (owner 2026-12-08): only a changed file's diff.
// Stacked, opening a file only moves the rows below the files, so there it holds at Full too.
const gitAlone = $derived(workspace.side.width !== "full" && workspace.sidebar === "git");
const bare = $derived(
  (workspace.side.width !== "full" || stacked) &&
    !terminalView &&
    !gitDiff &&
    (gitAlone || (!workspace.openPath && !workspace.other)),
);
// A file opened from anywhere (the palette, a link, Back) shows with the files, as Git keeps no editor.
let openedBefore = untrack(() => workspace.openPath);
$effect(() => {
  const path = workspace.openPath;
  if (path && path !== openedBefore && untrack(() => gitAlone)) workspace.sidebar = "files";
  openedBefore = path;
});
/** The drawer's height once the person dragged it; null: its share of the editor's height. */
let drawer = $state<number | null>(null);
let editorHeight = $state(0);
/** Room left for the file above the drawer, at least. */
const ABOVE_DRAWER = 120;
const drawerMax = $derived(Math.max(MIN_DOCK, editorHeight - ABOVE_DRAWER));

function resizeDrawer(height: number | null): void {
  drawer = height === null ? null : Math.round(Math.min(drawerMax, Math.max(MIN_DOCK, height)));
}

/**
 * The line between the files and the editor: the person drags it (panes-split.svelte.ts). Narrow, the files
 * sit above the editor (the container rule below), so it moves up and down there.
 */
let codeHeight = $state(0);
let filesWidth = $state(0);
let filesHeight = $state(0);
/** Narrow, a changed file's diff takes Git's place, and its Back returns to the list (as a task's files do). */
const diffAlone = $derived(stacked && gitAlone && !!gitDiff);
const splits = $derived(!bare && !terminalView && !diffAlone && codeWidth > 0);
const columns = $derived(
  splits && !stacked && panes.wide !== null ? `${wideWidth(panes.wide, codeWidth)}px minmax(0, 1fr)` : undefined,
);
const rows = $derived(
  splits && stacked && panes.stacked !== null
    ? `minmax(0, ${panes.stacked}fr) minmax(0, ${1 - panes.stacked}fr)`
    : undefined,
);

/** Under the files: closes the diff and the tabs (pinned and unsaved ones stay), so the files take the whole height. */
function closeEditor(): void {
  workspace.gitDiff = null;
  closeOtherTabs(workspace, null);
}

function resizeGroups(width: number): void {
  if (groupsRoom <= 0) return;
  groups = Math.min(Math.max(width, MIN_WIDTH), groupsRoom - MIN_WIDTH) / groupsRoom;
}
</script>

<div
  class="code"
  class:terminal-view={terminalView}
  class:bare
  class:diff-alone={diffAlone}
  class:stacked
  data-testid="code-sheet"
  style:grid-template-columns={columns}
  style:grid-template-rows={rows}
  bind:clientWidth={codeWidth}
  bind:clientHeight={codeHeight}
>
  {#if splits}
    <div
      class="panes-handle"
      class:stacked
      style:left={stacked ? undefined : `${filesWidth - 4}px`}
      style:top={stacked ? `${filesHeight - 4}px` : undefined}
    >
      {#if stacked}
        <Splitter
          label="Resize the files and the editor"
          width={codeHeight - filesHeight}
          min={MIN_DOCK}
          max={Math.max(MIN_DOCK, codeHeight - MIN_DOCK)}
          edge="bottom"
          onresize={(height) => setStacked(height, codeHeight)}
          onreset={() => setStacked(null, codeHeight)}
        />
      {:else}
        <Splitter
          label="Resize the files and the editor"
          width={filesWidth}
          max={Math.max(MIN_WIDTH, codeWidth - 240)}
          edge="left"
          onresize={(width) => setWide(width, codeWidth)}
          onreset={() => setWide(null, codeWidth)}
        />
      {/if}
    </div>
  {/if}
  <section class="side" aria-label="Project files, search and git" bind:clientWidth={filesWidth} bind:clientHeight={filesHeight}>
    <!-- Search's way back to the files; the files' own bar has the Search button. -->
    {#if workspace.sidebar === "search"}
      <div class="side-head">
        <button type="button" class="btn quiet sm" data-testid="code-back-files" onclick={() => showCode(workspace, "files")}
          ><Icon name="chevron-left" small />Files</button
        >
      </div>
    {/if}
    <!-- All three stay mounted: they keep their state and own their commands. -->
    {#each PANES as pane (pane.id)}
      <div
        class="pane"
        id="code-pane-{pane.id}"
        aria-label={pane.name}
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
      <!-- Stacked under the files: one press gives the files the whole height back. -->
      {#if stacked && !workspace.other}<button
          type="button"
          class="btn quiet sm icon close-editor"
          aria-label="Close all tabs"
          title="Close all tabs"
          data-testid="close-editor"
          onclick={closeEditor}><Icon name="close" small /></button
        >{/if}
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
  .code.diff-alone {
    grid-template-rows: minmax(0, 1fr);
  }
  .diff-alone > .side,
  .diff-alone .tab-row {
    display: none;
  }
  .code {
    position: relative;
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
  /* In a narrow place (the list layout's side at Side width) the panes sit above the editor, not beside it.
     The query lays out the first frame; `.stacked` then follows the width the script measured, which
     rounds (640.3px reads as 640), so the dragged rows never land on a beside layout and leave half empty. */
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
  .code.stacked:not(.bare, .terminal-view, .diff-alone) {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(0, 2fr) minmax(0, 3fr);
  }
  .code.stacked:not(.bare, .terminal-view, .diff-alone) > .side {
    border-right: 0;
    border-bottom: 1px solid var(--separator);
  }
  /* The side's expand and close sit at the end of the first bar (side/Side.svelte, --corner-room). */
  .side-head {
    flex: none;
    padding: var(--sp-2) calc(var(--sp-2) + var(--corner-room, 0px)) var(--sp-1) var(--sp-2);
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
    padding-inline-end: var(--corner-room, 0px);
    background: var(--s1);
  }
  .tab-strip {
    flex: 0 1 auto;
    min-width: 0;
  }
  .close-editor {
    flex: none;
    align-self: center;
    margin-inline: auto var(--sp-2);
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
  /* On the line between the files and the editor, out of the grid's flow. */
  .panes-handle {
    position: absolute;
    z-index: 2;
    top: 0;
    bottom: 0;
    width: var(--sp-2);
  }
  .panes-handle.stacked {
    top: auto;
    bottom: auto;
    left: 0;
    right: 0;
    width: auto;
    height: var(--sp-2);
  }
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
  /* Nothing to say about the file (no problems, no facts, no servers): no empty bar. */
  .foot:not(:has(> :not(.spacer))) {
    display: none;
  }
  .spacer {
    flex: 1;
  }
</style>
