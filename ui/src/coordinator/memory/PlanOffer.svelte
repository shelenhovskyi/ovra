<script lang="ts">
// The Coordinator offers to keep a plan once (variant A of the friendlier
// set-up, 2026-12-08): when it has started work of several tasks and the
// person never set "Keep a plan". Keep a plan turns it on, asks the
// Coordinator to write the plan of the work it started and opens Plan, which
// shows it being written; Not now turns it off. Either way it is not offered again.

import { agentSessions } from "../../agents/sessions.svelte";
import type { ProjectId } from "../../lib/protocol";
import { useOvra } from "../../shell/context";
import { memoryPage } from "./notes.svelte";
import { coordinatorPlans } from "./plan.svelte";

const { project }: { project: ProjectId } = $props();
const { transport } = useOvra();
const plans = coordinatorPlans(transport);
const sessions = agentSessions(transport);
let error = $state<string | null>(null);

async function answer(on: boolean): Promise<void> {
  error = null;
  try {
    if (!on) return await plans.setOn(project, false);
    await plans.keep(project, (text) => sessions.tellCoordinator(project, text));
    memoryPage.show("plan");
  } catch {
    error = "Could not change it. Try again.";
  }
}
</script>

<div class="offer" data-testid="plan-offer">
  <p>This has several steps. Keep a plan so you can see where it is?</p>
  <span class="buttons">
    <button type="button" class="btn quiet sm" onclick={() => void answer(false)}>Not now</button>
    <button type="button" class="btn primary sm" onclick={() => void answer(true)}>Keep a plan</button>
  </span>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</div>

<style>
  .offer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-2) var(--sp-4);
    padding: var(--sp-3) var(--sp-4);
    background: var(--s2);
    border-radius: var(--r-box);
  }
  p {
    flex: 1 1 16rem;
    margin: 0;
    color: var(--text-2);
  }
  .buttons {
    display: flex;
    gap: var(--btn-gap);
  }
  .error {
    flex-basis: 100%;
    color: var(--danger);
  }
</style>
