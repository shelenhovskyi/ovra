<script lang="ts">
// The project's Code sheet (docs/specs/redesign-board.md, K1a and D8): the
// whole project as it is on disk. On the left Files, Search and Git (the
// existing panels, one shown at a time); on the right the editor area with
// today's tabs and split, or the diff of a changed file. The sheet's frame
// draws the header and Close; this is its body.
//
// Mount it once per window and hide it while another sheet shows: it holds
// the panels' state and their commands (Mod+Shift+F, Ctrl+Shift+G and the
// like), which open the sheet through `showCode`.

import Git from "../git/Git.svelte";
import GitDiff from "../git/GitDiff.svelte";
import Search from "../search/Search.svelte";
import { useOvra } from "../shell/context";
import EditorGroup from "../shell/EditorGroup.svelte";
import { MIN_WIDTH } from "../shell/layout.svelte";
import Splitter from "../shell/Splitter.svelte";
import type { SidebarView } from "../shell/workspace.svelte";
import Tree from "../tree/Tree.svelte";
import { showCode } from "./show";

const { workspace } = useOvra();

/** The side's panes, in their tab order. */
const PANES: { id: SidebarView; name: string }[] = [
  { id: "files", name: "Files" },
  { id: "search", name: "Search" },
  { id: "git", name: "Git" },
];

/** The git diff shown instead of the open file, if it is of this project. */
const gitDiff = $derived(workspace.gitDiff?.project === workspace.project?.id ? workspace.gitDiff : null);

const tabButtons: Partial<Record<SidebarView, HTMLButtonElement>> = {};

/** Arrows move between the pane tabs and show the pane, as a tab list does. */
function onTabKeydown(event: KeyboardEvent, index: number): void {
  const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
  const to =
    event.key === "Home"
      ? 0
      : event.key === "End"
        ? PANES.length - 1
        : step
          ? (index + step + PANES.length) % PANES.length
          : null;
  if (to === null) return;
  event.preventDefault();
  const pane = PANES[to].id;
  showCode(workspace, pane);
  tabButtons[pane]?.focus();
}

/** The two editor groups' share of the width: the left one's. */
let groups = $state(0.5);
const GROUP_HANDLE = 8;
let groupsWidth = $state(0);
const groupsRoom = $derived(Math.max(0, groupsWidth - GROUP_HANDLE));
const groupColumns = $derived(`minmax(0, ${groups}fr) ${GROUP_HANDLE}px minmax(0, ${1 - groups}fr)`);

function resizeGroups(width: number): void {
  if (groupsRoom <= 0) return;
  groups = Math.min(Math.max(width, MIN_WIDTH), groupsRoom - MIN_WIDTH) / groupsRoom;
}
</script>

<div class="code" data-testid="code-sheet">
  <section class="side" aria-label="Project files, search and git">
    <div class="side-head">
      <div class="panes" role="tablist" aria-label="Code panes">
        {#each PANES as pane, index (pane.id)}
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
  <section class="editor" aria-label="Editor">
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
  </section>
</div>

<style>
  .code {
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
</style>
