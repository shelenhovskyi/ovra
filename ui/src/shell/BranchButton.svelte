<script lang="ts">
// The open project's current branch, quietly beside its name in the top bar,
// read again whenever git says something changed (a switch in a terminal
// too). A press opens the branch menu right under it; the side panel stays
// as it is. Nothing shows outside a git repository or on a detached HEAD.
// Beside it, small counts of what is not done yet, zeros left out (owner
// 2026-12-08): changes in the folder not committed, commits to get and to
// upload (SyncButtons, which settles them there), tasks with changes in
// their own copies. Each opens where it is dealt with.
import { agentSessions } from "../agents/sessions.svelte";
import { showCode } from "../code/show";
import BranchMenu from "../git/BranchMenu.svelte";
import { BranchChooser } from "../git/chooser.svelte";
import { inCopies } from "../git/whose";
import type { Project, SessionId } from "../lib/protocol";
import { openContextMenu } from "../menu/context-menu.svelte";
import { useOvra } from "./context";
import Icon from "./Icon.svelte";
import SyncButtons from "./SyncButtons.svelte";

let { project }: { project: Project } = $props();
const { transport, workspace } = useOvra();
const sessions = agentSessions(transport);

let branch = $state<string | null>(null);
/** Changed files in the folder and commits not uploaded, from the same reading as the branch. */
let changes = $state(0);
let ahead = $state(0);
let behind = $state(0);
let upstream = $state<string | null>(null);
/** Tasks with changes in their copies: a task's parts count as their task, their files summed. */
const copies = $derived.by(() => {
  const tasks = new Map<SessionId, number>();
  for (const copy of inCopies(sessions.reviews.values(), id)) {
    const role = sessions.roles.get(copy.session);
    const task = (role?.kind === "worker" && role.coordinator) || copy.session;
    tasks.set(task, (tasks.get(task) ?? 0) + copy.files);
  }
  return [...tasks].map(([session, files]) => ({ session, files }));
});
let copiesButton = $state<HTMLElement>();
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

/** One task: its conversation; several: a menu of them. */
function openCopies(): void {
  const [only, ...more] = copies;
  if (!only) return;
  if (more.length === 0) {
    workspace.openTask(only.session);
    return;
  }
  const at = copiesButton?.getBoundingClientRect();
  openContextMenu(
    { x: at?.left ?? 0, y: (at?.bottom ?? 0) + 4, returnFocus: copiesButton },
    copies.map((copy) => ({
      label: `${sessions.name(copy.session)} · ${copy.files} ${copy.files === 1 ? "file" : "files"}`,
      run: () => workspace.openTask(copy.session),
    })),
  );
}

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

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
  {#if changes > 0}
    <button
      type="button"
      class="count tip"
      data-testid="top-changes"
      data-tip={`${plural(changes, "change")} not committed`}
      aria-label={`${plural(changes, "change")} not committed, open Git`}
      onclick={() => showCode(workspace, "git")}><Icon name="edited" small />{changes}</button
    >
  {/if}
  {#if upstream}
    <SyncButtons project={id} {upstream} {ahead} {behind} onsynced={() => reload()} />
  {/if}
  {#if chooser}
    <BranchMenu source={chooser} id="top-branch-menu" anchor={button} {place} onclose={closed} />
  {/if}
{/if}
{#if copies.length > 0}
  <button
    type="button"
    class="count tip"
    data-testid="top-copies"
    data-tip={`${plural(copies.length, "task has", "tasks have")} changes in ${copies.length === 1 ? "its own copy" : "their own copies"}`}
    aria-label={`${plural(copies.length, "task")} with changes in ${copies.length === 1 ? "its own copy" : "their own copies"}`}
    aria-haspopup={copies.length > 1 ? "menu" : undefined}
    bind:this={copiesButton}
    onclick={openCopies}><Icon name="copy" small />{copies.length}</button
  >
{/if}

<style>
  .count {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--sp-1);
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
  }
  .count:hover {
    color: var(--text);
    background: var(--s3);
  }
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
