<script lang="ts">
// The plan at a glance beside a Coordinator row (ADR 0034): a small ring of
// the stops done and "2/5"; pressing it opens the Plan page. Only while the
// project keeps a plan with stops.
import type { ProjectId } from "../../lib/protocol";
import { useOvra } from "../../shell/context";
import { memoryPage } from "./notes.svelte";
import { coordinatorPlans } from "./plan.svelte";

const { project, onopen }: { project: ProjectId; onopen: () => void } = $props();
const { transport } = useOvra();
const plans = coordinatorPlans(transport);

$effect(() => plans.watch(project));

const stops = $derived(plans.plan(project)?.on ? (plans.plan(project)?.stops ?? []) : []);
const done = $derived(stops.filter((s) => s.state === "done").length);
/** The ring's circumference at r = 6. */
const AROUND = 2 * Math.PI * 6;
</script>

{#if stops.length > 0}
  <button
    type="button"
    class="ring"
    data-testid="plan-ring"
    title="Plan: {done} of {stops.length} stops done"
    aria-label="Plan: {done} of {stops.length} stops done"
    onclick={() => {
      onopen();
      memoryPage.show("plan");
    }}
  >
    <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
      <circle cx="8" cy="8" r="6" class="track" />
      <circle
        cx="8"
        cy="8"
        r="6"
        class="done"
        stroke-dasharray="{(AROUND * done) / stops.length} {AROUND}"
        transform="rotate(-90 8 8)"
      />
    </svg>
    <span aria-hidden="true">{done}/{stops.length}</span>
  </button>
{/if}

<style>
  .ring {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--sp-1);
    padding: var(--sp-1);
    font: var(--t-caption);
    color: var(--text-2);
    background: none;
    border: 0;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  .ring:hover {
    background: var(--sel);
  }
  circle {
    fill: none;
    stroke-width: 2.5;
  }
  .track {
    stroke: var(--separator);
  }
  .done {
    stroke: var(--accent);
  }
</style>
