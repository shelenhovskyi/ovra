<script lang="ts">
// The open project's current branch, quietly beside its name in the top bar,
// read again whenever git says something changed (a switch in a terminal
// too). Nothing shows outside a git repository or on a detached HEAD.
// What the branch has not done yet rides in the same capsule as words,
// zeros left out (owner 2026-12-10, variant B): "dev · 1 changed · 1 to
// push"; a narrow bar says "dev · 2 to do" (TopBar folds it). A press opens
// those as rows with their buttons (BranchStatus), or the branch menu when
// nothing waits. The branch keeps its name: it gives way only after the
// words beside it.
import BranchMenu from "../git/BranchMenu.svelte";
import { BranchChooser } from "../git/chooser.svelte";
import type { Project } from "../lib/protocol";
import BranchStatus from "./BranchStatus.svelte";
import { useOvra } from "./context";
import Icon from "./Icon.svelte";

let { project }: { project: Project } = $props();
const { transport } = useOvra();

let branch = $state<string | null>(null);
/** Changed files in the folder, and commits to push and to pull, from the same reading as the branch. */
let changes = $state(0);
let ahead = $state(0);
let behind = $state(0);
let upstream = $state<string | null>(null);
let chooser = $state<BranchChooser | null>(null);
let status = $state(false);
let place = $state("");
let button = $state<HTMLElement>();
let around = $state<HTMLElement>();
// The id alone: a new object for the same project (trusted, say) reads nothing again.
const id = $derived(project.id);
/** Reads the branch again; set while a project is shown. */
let reload = (): void => {};

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
/** What waits, as the capsule says it. */
const parts = $derived([
  ...(changes > 0 ? [`${changes} changed`] : []),
  ...(ahead > 0 ? [`${ahead} to push`] : []),
  ...(behind > 0 ? [`${behind} to pull`] : []),
]);
/** The same for a screen reader, whole. */
const said = $derived(
  [
    ...(changes > 0 ? [`${plural(changes, "file")} changed`] : []),
    ...(ahead > 0 ? [`${plural(ahead, "commit")} to push`] : []),
    ...(behind > 0 ? [`${plural(behind, "commit")} to pull`] : []),
  ].join(", "),
);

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
        if (mine !== latest) return;
        const status = reply.type === "git.status" ? reply.data : null;
        branch = status?.branch ?? null;
        changes = status ? status.files.length + status.truncated : 0;
        upstream = status?.upstream ?? null;
        ahead = upstream && status ? status.ahead : 0;
        behind = upstream && status ? status.behind : 0;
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
    status = false;
    off();
  };
});

// Everything settled while the rows were open: nothing left to show.
$effect(() => {
  if (status && parts.length === 0) status = false;
});

/** Fixed under the button, kept inside the window: the bar clips what lies in it. */
function under(width: number): string {
  const at = button?.getBoundingClientRect();
  if (!at) return "";
  const left = Math.max(8, Math.min(at.left, window.innerWidth - width - 8));
  return `position: fixed; top: ${at.bottom + 4}px; left: ${left}px; z-index: 100; width: ${width}px;`;
}

function toggle(): void {
  if (chooser || status) {
    chooser = null;
    status = false;
    return;
  }
  if (parts.length > 0) {
    place = under(340);
    status = true;
  } else switchBranch();
}

function switchBranch(): void {
  status = false;
  place = under(300);
  chooser = new BranchChooser(transport, id);
}

function closed(): void {
  chooser = null;
  // A switch made here reads the branch at once, before git's own event.
  reload();
}
</script>

{#if branch}
  <span class="branch" bind:this={around}>
    <button
      type="button"
      class="capsule"
      class:tip={!chooser && !status}
      data-testid="top-branch"
      data-tip={parts.length > 0 ? undefined : "Switch branch"}
      aria-label={said ? `Branch ${branch}, ${said}` : `Branch ${branch}, switch branch`}
      aria-haspopup="dialog"
      aria-expanded={!!chooser || status}
      aria-controls={chooser ? "top-branch-menu" : undefined}
      bind:this={button}
      onclick={toggle}
      ><Icon name="branch" small /><span class="name" class:whole={branch.length <= 12}>{branch}</span
      >{#if parts.length > 0}<span class="state long" data-testid="top-state">{#each parts as part (part)}<span class="sep">{" · "}</span>{part}{/each}</span
        ><span class="state short"><span class="sep">{" · "}</span>{parts.length} to do</span>{/if}</button
    >
  </span>
  {#if status}
    <BranchStatus
      project={id}
      {upstream}
      {changes}
      {ahead}
      {behind}
      {place}
      {around}
      onclose={() => (status = false)}
      onswitch={switchBranch}
      onsynced={() => reload()}
    />
  {/if}
  {#if chooser}
    <BranchMenu source={chooser} id="top-branch-menu" anchor={button} {place} onclose={closed} />
  {/if}
{/if}

<style>
  .branch {
    display: inline-flex;
    /* Gives way after the words beside it: the name keeps a dozen letters. */
    flex: 0 1 auto;
    min-width: 0;
    max-width: 48ch;
  }
  .capsule {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: var(--sp-1);
    min-width: 0;
    height: var(--ctl-sm);
    padding: 0 var(--sp-2);
    font: inherit;
    font-size: var(--fs-ui);
    font-variant-numeric: tabular-nums;
    color: var(--text-2);
    background: none;
    border: 0;
    border-radius: var(--r-control);
    cursor: pointer;
    white-space: nowrap;
  }
  .capsule:hover,
  .capsule[aria-expanded="true"] {
    color: var(--text);
    background: var(--s3);
  }
  .capsule :global(svg),
  .state {
    flex: none;
  }
  .name {
    /* A long name is cut, never below about a dozen letters; a short one stays whole. */
    min-width: 12ch;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .whole {
    flex: none;
    min-width: auto;
  }
  .sep {
    color: var(--text-3);
    white-space: pre;
  }
  .short {
    display: none;
  }
</style>
