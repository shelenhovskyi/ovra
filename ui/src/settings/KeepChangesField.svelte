<script lang="ts">
// Settings > Agents: who keeps a finished task's changes
// (docs/specs/auto-keep.md). Automatically by default: Ovra keeps them once
// the task asked for review, its check passed and nothing needs the person;
// Undo stays until a commit. The core keeps the choice.
import { untrack } from "svelte";
import { coordinatorThread } from "../coordinator/thread.svelte";
import { CoreError } from "../lib/transport";
import { useOvra } from "../shell/context";

const { transport, workspace } = useOvra();
const threads = coordinatorThread(transport);
const project = $derived(workspace.project?.id ?? null);
$effect(() => {
  if (project) threads.watch(project);
});
/** The project's Coordinator decides On its own: it keeps work that passed its check whatever this says (ADR 0028). */
const alone = $derived(project !== null && threads.decides(project) === "alone");
let on = $state<boolean | null>(null);
let error = $state<string | null>(null);

$effect(() =>
  untrack(() => {
    void transport.call({ method: "review.auto_keep" }).then(
      ({ data }) => (on = data.on),
      () => undefined,
    );
  }),
);

async function set(value: boolean): Promise<void> {
  error = null;
  try {
    on = (await transport.call({ method: "review.set_auto_keep", params: { on: value } })).data.on;
  } catch (err) {
    error = err instanceof CoreError ? err.error.message : String(err);
  }
}
</script>

{#if on !== null}
  <div class="xrow">
    <span class="text"><label for="keep-changes">Keep changes</label></span>
    <select
      id="keep-changes"
      value={on ? "auto" : "review"}
      onchange={(e) => void set(e.currentTarget.value === "auto")}
      title="Automatically: once a task is done and its check passed. Conflicts, failed checks and protected files still wait for you. Undo works until you commit."
      data-testid="keep-changes"
    >
      <option value="auto">Automatically</option>
      <option value="review">After I review them</option>
    </select>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
  </div>
  {#if !on && alone}<p class="note" data-testid="keep-changes-alone">On its own keeps it in this project.</p>{/if}
{/if}

<style>
  .xrow {
    min-height: calc(44px - 2 * var(--sp-2));
  }
  .note {
    margin: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  .error {
    margin: 0;
    color: var(--danger);
  }
</style>
