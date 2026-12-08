<script lang="ts">
// The way into the plan from the Coordinator's header (ADR 0034): a quiet
// "Plan" word while the project keeps a plan. No ring or count: next to tasks
// they read as a task's progress (owner, 2026-12-08); the stop it is at shows
// in the tooltip, the whole line on the Plan page.
import type { ProjectId } from "../../lib/protocol";
import { useOvra } from "../../shell/context";
import { memoryPage } from "./notes.svelte";
import { coordinatorPlans } from "./plan.svelte";

const { project }: { project: ProjectId } = $props();
const { transport } = useOvra();
const plans = coordinatorPlans(transport);

$effect(() => plans.watch(project));

const plan = $derived(plans.plan(project));
const now = $derived(plan?.stops?.find((s) => s.state === "now")?.title);
</script>

{#if plan?.on === true}
  <button
    type="button"
    class="btn quiet sm"
    data-testid="plan-open"
    title={now ? `Plan, now: ${now}` : "Plan"}
    onclick={() => memoryPage.show("plan")}>Plan</button
  >
{/if}
