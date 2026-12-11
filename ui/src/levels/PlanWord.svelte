<script lang="ts">
// A quiet word by a Claude task's model word when its plan is near a usage
// limit: "Limit 86% · resets 18:40" (Settings > Extras > Plan limits, off by
// default). Asked again after each turn; below 80% it says nothing.
import { agentPrefs } from "../agents/prefs.svelte";
import { DEFAULT_ACCOUNT } from "../agents/setup/claude-accounts.svelte";
import type { PlanWindow, SessionInfo } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { planUsageNow } from "./plan.svelte";
import { planLine, planWord } from "./usage";

let { session }: { session: SessionInfo } = $props();

const { transport } = useOvra();

let windows = $state<PlanWindow[]>([]);

const word = $derived(agentPrefs.planLimits ? planWord(windows) : null);

$effect(() => {
  // Again after each turn: the usage the turn ended with is new.
  void session.usage;
  const id = session.id;
  if (!agentPrefs.planLimits || session.status.state !== "idle") return;
  let gone = false;
  transport
    .call({ method: "agents.plan_usage", params: { session: id } })
    .then((reply) => {
      if (gone) return;
      windows = reply.data.windows;
      planUsageNow.heard(session.account ?? DEFAULT_ACCOUNT, windows);
    })
    .catch(() => {
      // An older claude, or the task ended: nothing to say.
    });
  return () => {
    gone = true;
  };
});
</script>

{#if word}
  <span class="plan" title={windows.map((w) => planLine(w)).join("\n")} data-testid="plan-word">{word}</span>
{/if}

<style>
  .plan {
    flex: none;
    color: var(--warn);
    font: var(--t-small);
    white-space: nowrap;
  }
</style>
