<script lang="ts">
// The open project's current branch, quietly beside its name in the top bar,
// read again whenever git says something changed (a switch in a terminal
// too). A press opens the Git panel's branch menu. Nothing shows outside a
// git repository or on a detached HEAD.
import { listCommands } from "../keys/commands";
import type { Project } from "../lib/protocol";
import { useOvra } from "./context";
import Icon from "./Icon.svelte";

let { project }: { project: Project } = $props();
const { transport } = useOvra();

let branch = $state<string | null>(null);
// The id alone: a new object for the same project (trusted, say) reads nothing again.
const id = $derived(project.id);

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
  const off = transport.onEvent((event) => {
    if (event.type === "fs.git_changed" && event.data.project === project) load();
  });
  return () => {
    latest = -1;
    off();
  };
});

function switchBranch(): void {
  void listCommands()
    .find((c) => c.id === "git.switch_branch")
    ?.run();
}
</script>

{#if branch}
  <button
    type="button"
    class="branch tip"
    data-testid="top-branch"
    data-tip="Switch branch"
    aria-label={`Branch ${branch}, switch branch`}
    onclick={switchBranch}><Icon name="branch" small /><span class="name">{branch}</span></button
  >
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
  .branch:hover {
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
