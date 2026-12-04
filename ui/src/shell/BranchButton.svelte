<script lang="ts">
// The open project's current branch, quietly beside its name in the top bar,
// read again whenever git says something changed (a switch in a terminal
// too). A press opens the branch menu right under it; the side panel stays
// as it is. Nothing shows outside a git repository or on a detached HEAD.
import BranchMenu from "../git/BranchMenu.svelte";
import { BranchChooser } from "../git/chooser.svelte";
import type { Project } from "../lib/protocol";
import { useOvra } from "./context";
import Icon from "./Icon.svelte";

let { project }: { project: Project } = $props();
const { transport } = useOvra();

let branch = $state<string | null>(null);
let chooser = $state<BranchChooser | null>(null);
let place = $state("");
let button = $state<HTMLElement>();
// The id alone: a new object for the same project (trusted, say) reads nothing again.
const id = $derived(project.id);
/** Reads the branch again; set while a project is shown. */
let reload = (): void => {};

$effect(() => {
  const project = id;
  branch = null;
  // Only the latest answer counts: an older one may arrive after it.
  let latest = 0;
  const load = (): void => {
    const mine = ++latest;
    transport
      .call({ method: "git.status", params: { project } })
      .then((reply) => {
        // A folder without git answers `git.no_repo`.
        if (mine === latest) branch = reply.type === "git.status" ? reply.data.branch : null;
      })
      .catch(() => {
        // Not a git repository, or the core is gone: no branch to show.
        if (mine === latest) branch = null;
      });
  };
  load();
  reload = load;
  const off = transport.onEvent((event) => {
    if (event.type === "fs.git_changed" && event.data.project === project) load();
  });
  return () => {
    latest = -1;
    chooser = null;
    off();
  };
});

function toggle(): void {
  if (chooser) {
    chooser = null;
    return;
  }
  // Fixed, so the bar's clipping and the panels under it do not cut it.
  const at = button?.getBoundingClientRect();
  place = at ? `position: fixed; top: ${at.bottom + 4}px; left: ${at.left}px; z-index: 100; width: 300px;` : "";
  chooser = new BranchChooser(transport, id);
}

function closed(): void {
  chooser = null;
  // A switch made here reads the branch at once, before git's own event.
  reload();
}
</script>

{#if branch}
  <button
    type="button"
    class="branch"
    class:tip={!chooser}
    data-testid="top-branch"
    data-tip="Switch branch"
    aria-label={`Branch ${branch}, switch branch`}
    aria-expanded={!!chooser}
    aria-controls="top-branch-menu"
    bind:this={button}
    onclick={toggle}><Icon name="branch" small /><span class="name">{branch}</span></button
  >
  {#if chooser}
    <BranchMenu source={chooser} id="top-branch-menu" anchor={button} {place} onclose={closed} />
  {/if}
{/if}

<style>
  .branch {
    position: relative;
    display: inline-flex;
    /* Gives way long before the project name does. */
    flex: 0 100 auto;
    align-items: center;
    gap: var(--sp-1);
    /* At its narrowest, the icon alone; the label still names the branch. */
    min-width: calc(var(--sp-2) * 2 + 16px);
    max-width: 20ch;
    overflow: hidden;
    height: var(--ctl-sm);
    padding: 0 var(--sp-2);
    font: inherit;
    font-size: var(--fs-ui);
    color: var(--text-2);
    background: none;
    border: 0;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  .branch:hover,
  .branch[aria-expanded="true"] {
    color: var(--text);
    background: var(--s3);
  }
  .branch :global(svg) {
    flex: none;
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
