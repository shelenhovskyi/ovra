<script lang="ts">
// Sidebar: the start screen until a project is open, then its file tree.
// Mod+O (the system's folder dialog, else Ovra's folder browser) opens a
// folder from both; dropping a
// folder onto the window opens it from the start screen only, so a drop on
// the editor or a terminal never switches the project. With a project open,
// a drop on the file tree copies into it (FileTree).
import { tick, untrack } from "svelte";
import { showCode } from "../code/show";
import { forgetTabs, modeOf, renameTabs, tabs } from "../editor/open-files.svelte";
import { listCommands, registerCommand } from "../keys/commands";
import { useOvra } from "../shell/context";
import FileTree from "./FileTree.svelte";
import FolderBrowser from "./FolderBrowser.svelte";
import { FolderOpener } from "./folder-opener.svelte";
import ProjectList from "./ProjectList.svelte";

const { transport, workspace } = useOvra();
const opener = new FolderOpener(transport, (project) => {
  workspace.openPath = null;
  workspace.mode = "view";
  workspace.project = project;
});

$effect(() =>
  registerCommand({ id: "tree.open_folder", title: "Open folder…", keys: "Mod+O", run: () => opener.pick() }),
);

// Back to the files from Search or Git, as Mod+Shift+F and Ctrl+Shift+G go there.
$effect(() => {
  if (!workspace.project) return;
  return registerCommand({
    id: "tree.focus",
    title: "Show files",
    keys: "Mod+Shift+E",
    run: async () => {
      showCode(workspace, "files");
      await tick();
      document.querySelector<HTMLElement>('[role="tree"]')?.focus();
    },
  });
});

$effect(() =>
  transport.onDrop?.((drop) => {
    if (!workspace.project) void opener.drop(drop.paths);
  }),
);

// A failed Mod+O with a project on screen shows here, in the files view.
$effect(() => {
  if (opener.error && workspace.project && !opener.browsing) untrack(() => (workspace.sidebar = "files"));
});

// An error about another folder does not follow onto the start screen.
$effect(() => {
  if (!workspace.project) untrack(() => (opener.error = null));
});
</script>

{#if opener.browsing}
  <FolderBrowser {transport} {opener} onclose={() => (opener.browsing = false)} />
{/if}
{#if workspace.project}
  <!-- Only over a tree: the start screen has its own headings. -->
  <h2 class="visually-hidden">File tree</h2>
  {#if opener.error && !opener.browsing}
    <p class="error" role="alert">
      {opener.error}
      <button class="btn quiet sm" type="button" onclick={() => (opener.error = null)}>Dismiss</button>
    </p>
  {/if}
  {#key workspace.project.id}
    <FileTree
      {transport}
      project={workspace.project.id}
      openPath={workspace.openPath}
      root={workspace.project.root}
      onopen={(path, mode) => workspace.openFile(path, mode ?? modeOf(path))}
      onkeep={(path) => tabs.current?.makePermanent(path)}
      onreveal={() => (workspace.sidebar = "files")}
      onmoved={(from, to) => renameTabs(workspace, from, to)}
      ontrashed={(paths) => forgetTabs(workspace, paths)}
      onsearch={() => void listCommands().find((command) => command.id === "search.show")?.run()}
    />
  {/key}
{:else}
  <ProjectList {transport} {opener} />
{/if}

<style>
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .error {
    margin: 0;
    padding: var(--sp-2) var(--sp-3);
    color: var(--danger);
  }
  .error button {
    margin-left: var(--sp-2);
  }
</style>
