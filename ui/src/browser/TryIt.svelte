<script lang="ts">
// "Try it" in a task that is ready (try-it.svelte.ts): one press runs the
// project's servers in the agent's copy and shows the page in the browser
// pane. Shown only when the project defines servers and the agent's browser
// can run here.
import type { ProjectId, SessionId } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { TryIt } from "./try-it.svelte";

let { project, session }: { project: ProjectId; session: SessionId } = $props();
const { transport } = useOvra();

let model = $state<TryIt | null>(null);
$effect(() => {
  const next = new TryIt(transport, project, session);
  model = next;
  void next.load();
  return () => next.dispose();
});

const first = $derived(model?.definitions[0] ?? null);
const starting = $derived(model?.state.kind === "starting");
</script>

{#if model?.available && first}
  <div class="try" data-testid="try-it">
    <button type="button" class="btn sm" disabled={starting} onclick={() => void model?.run()}>Try it</button>
    <span class="muted" aria-live="polite">{starting ? `Starting ${first.name}…` : `Opens ${first.name} with these changes`}</span>
    {#if model.state.kind === "failed"}
      <p class="error" role="alert">{model.state.message}</p>
    {/if}
  </div>
{/if}

<style>
  .try {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-2);
  }
  .muted {
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
  .error {
    flex-basis: 100%;
    margin: 0;
    color: var(--danger);
  }
</style>
