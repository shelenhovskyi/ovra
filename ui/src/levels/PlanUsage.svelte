<script lang="ts">
// Settings > Agents, with Plan limits on: each usage window of the plan,
// how much is used and when it resets. A running Claude task asks the plan;
// with none running there is nobody to ask.
import { untrack } from "svelte";
import type { PlanWindow } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { planLine } from "./usage";

const { transport } = useOvra();

let windows = $state<PlanWindow[] | null>(null);
let failed = $state(false);

$effect(() =>
  untrack(() => {
    transport
      .call({ method: "agents.plan_usage", params: {} })
      .then((reply) => (windows = reply.data.windows))
      .catch(() => (failed = true));
  }),
);
</script>

<div class="xrow" data-testid="plan-usage">
  <span class="text"
    ><span>Plan limits</span><span class="hint"
      >{#if windows && windows.length > 0}{windows.map((w) => planLine(w)).join(" · ")}{:else if windows}This account has no plan limits.{:else if failed}Shows while a task runs.{:else}Checking…{/if}</span
    ></span
  >
</div>
