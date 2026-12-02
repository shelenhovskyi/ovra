<script lang="ts">
// The loosened line in the top bar (docs/specs/redesign-board.md, A5): while
// any task of the project has full access, "1 task with full access" stays
// in sight. It lists them, each with Turn off, and stops them all at once.
import { agentSessions } from "../agents/sessions.svelte";
import { isEnded } from "../agents/status";
import { announce } from "../kit/announce.svelte";
import { inside } from "../kit/inside";
import Popover from "../kit/Popover.svelte";
import type { AccessLevel, Project, SessionInfo } from "../lib/protocol";
import { reason } from "../policy/policy.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { fullAccessTasks, turnOffLevel } from "./levels";
import { LEVEL_NAMES } from "./words";

/** `level`: what the project's new tasks start with; Turn off gives a task that, below Full access. */
let { project, level }: { project: Project; level: AccessLevel } = $props();

const { transport } = useOvra();
const sessions = agentSessions(transport);

let open = $state(false);
let busy = $state(false);
let error = $state<string | null>(null);

const tasks = $derived(
  fullAccessTasks(
    sessions.inProject(project.id).filter((s) => !isEnded(s.status)),
    (id) => sessions.workers(id),
    level,
  ),
);
const label = $derived(tasks.length === 1 ? "1 task with full access" : `${tasks.length} tasks with full access`);

$effect(() => {
  if (tasks.length === 0) open = false;
});

async function act(work: () => Promise<unknown>, done: string): Promise<void> {
  busy = true;
  error = null;
  try {
    await work();
    announce(done);
  } catch (err) {
    error = reason(err);
  } finally {
    busy = false;
  }
}

function turnOff(task: SessionInfo): Promise<void> {
  const to = turnOffLevel(level, task.mode);
  return act(
    () => transport.call({ method: "agents.set_access", params: { session: task.id, level: to } }),
    `${task.title} now has ${LEVEL_NAMES[to]}.`,
  );
}

async function stopAll(): Promise<void> {
  const ids = tasks.map((t) => t.id);
  await act(async () => {
    const results = await Promise.allSettled(ids.map((id) => sessions.stop(id)));
    const failed = results.filter((r) => r.status === "rejected").length;
    if (failed > 0) throw new Error(failed === 1 ? "1 task did not stop." : `${failed} tasks did not stop.`);
  }, "Every task with full access was asked to stop.");
}
</script>

{#if tasks.length > 0}
  <span class="full">
    <button
      type="button"
      class="btn quiet sm"
      aria-haspopup="dialog"
      aria-expanded={open}
      data-testid="full-access-tasks"
      onclick={() => (open = !open)}><Icon name="shield-alert" small /><span class="label">{label}</span></button
    >
    {#if open}
      <div class="place" {@attach inside}>
        <Popover label="Tasks with full access" onclose={() => (open = false)}>
          <div class="list">
            {#each tasks as task (task.id)}
              <span class="row" data-testid="full-access-task">
                <span class="title" title={task.title}>{task.title}</span>
                <button
                  type="button"
                  class="btn quiet sm"
                  disabled={busy}
                  title="Give it {LEVEL_NAMES[turnOffLevel(level, task.mode)]}"
                  onclick={() => void turnOff(task)}>Turn off</button
                >
              </span>
            {/each}
            <hr />
            <span class="row end">
              <button
                type="button"
                class="btn quiet sm"
                disabled={busy}
                data-testid="full-access-stop"
                onclick={() => void stopAll()}><Icon name="stop" small />Stop these agents</button
              >
            </span>
            {#if error}<p class="error" role="alert">{error}</p>{/if}
          </div>
        </Popover>
      </div>
    {/if}
  </span>
{/if}

<style>
  .full {
    position: relative;
    display: inline-flex;
    min-width: 0;
  }
  /* Warm only where it is a risk (P0-3). */
  .full > .btn {
    color: var(--warn);
  }
  .label {
    white-space: nowrap;
  }
  .place {
    position: absolute;
    top: 100%;
    right: 0;
    z-index: 3;
    width: min(340px, 80vw);
    margin-top: var(--sp-1);
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--btn-gap);
    min-width: 0;
  }
  .end {
    justify-content: flex-end;
  }
  .title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .quiet {
    margin: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  hr {
    width: 100%;
    margin: 0;
    border: 0;
    border-top: 1px solid var(--separator);
  }
  .error {
    margin: 0;
    color: var(--danger);
    font: var(--t-small);
  }
</style>
