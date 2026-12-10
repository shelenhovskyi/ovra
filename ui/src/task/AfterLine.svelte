<script lang="ts">
// A task that follows another one (docs/specs/task-after-task.md), above its
// dock while that task is not kept: it waits for that task's keep, its own
// keep waits for it, or that task was discarded and the person starts this
// one from the project or drops it. Drop acts at once with an Undo line: it
// is sent when the line goes.
import { onDestroy } from "svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { offerUndo } from "../kit/app-undo";
import type { SessionInfo } from "../lib/protocol";
import { useOvra } from "../shell/context";

let { session }: { session: SessionInfo } = $props();

/** How long Drop can be taken back before it is sent. */
const UNDO_MS = 6000;

const { transport, workspace } = useOvra();
const sessions = agentSessions(transport);

const role = $derived(sessions.roles.get(session.id));
const after = $derived(role?.kind === "worker" ? role.after : null);
const task = $derived(role?.kind === "worker" ? role.task : null);
const first = $derived(after?.first ? (sessions.byId.get(after.first) ?? null) : null);
const name = $derived(first?.title || "the first task");

let busy = $state(false);
let error = $state<string | null>(null);
/** A pressed Drop: its timer and the task it drops, fixed when pressed (the page may show another task by then). */
let dropping = $state<{ timer: ReturnType<typeof setTimeout>; project: string; task: string } | null>(null);

async function unlink(drop: boolean, which = task ? { project: session.project, task } : null): Promise<void> {
  if (!which) return;
  busy = true;
  error = null;
  try {
    const next = await sessions.unlink(which.project, which.task, drop);
    if (!drop && next && next !== session.id) workspace.openTask(next);
  } catch (err) {
    error = err instanceof Error ? err.message : String(err);
  } finally {
    busy = false;
  }
}

function drop(): void {
  if (!task) return;
  const which = { project: session.project, task };
  const timer = setTimeout(() => {
    dropping = null;
    void unlink(true, which);
  }, UNDO_MS);
  dropping = { timer, ...which };
}

function undo(): void {
  if (dropping) clearTimeout(dropping.timer);
  dropping = null;
}

// Cmd+Z outside a text field takes Drop back while its Undo shows.
$effect(() => (dropping ? offerUndo({ run: undo }) : undefined));

// Leaving the task before the line goes still drops it: the person pressed Drop.
onDestroy(() => {
  if (!dropping) return;
  clearTimeout(dropping.timer);
  void sessions.unlink(dropping.project, dropping.task, true).catch(() => {});
});
</script>

{#if after?.state}
  <div class="after" data-testid="task-after" role="status">
    {#if dropping}
      <span class="text">Dropped. It stops and its changes go.</span>
      <button type="button" class="btn sm" onclick={undo}>Undo</button>
    {:else if after.state === "discarded"}
      <span class="text">“{name}” was discarded, so this task has nothing to build on.</span>
      <button type="button" class="btn quiet sm" disabled={busy} onclick={drop}>Drop</button>
      <button type="button" class="btn primary sm" disabled={busy} onclick={() => void unlink(false)}
        >Start from the project</button
      >
    {:else}
      <span class="text"
        >{after.state === "waits" ? "Starts once" : "Builds on"}
        {#if first}<button type="button" class="link" onclick={() => first && workspace.openTask(first.id)}
            >“{name}”</button
          >{:else}“{name}”{/if}{after.state === "waits" ? " is kept." : ": keep that task first."}</span
      >
      <!-- A way out when the first task is never decided. A task on top already has work of its own, which starting again would lose. -->
      {#if after.state === "waits"}
        <button type="button" class="btn quiet sm" disabled={busy} onclick={() => void unlink(false)}
          >Start now from the project</button
        >
      {/if}
    {/if}
    {#if error}<span class="error" role="alert">{error}</span>{/if}
  </div>
{/if}

<style>
  .after {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--btn-gap);
    padding: var(--sp-2) var(--sp-3);
    color: var(--text-2);
    font: var(--t-small);
  }
  .text {
    flex: 1;
    min-width: 0;
  }
  .link {
    padding: 0;
    color: var(--accent);
    font: inherit;
    background: none;
    border: 0;
    cursor: pointer;
  }
  .link:hover {
    text-decoration: underline;
  }
  .error {
    flex-basis: 100%;
    color: var(--danger);
  }
</style>
