<script lang="ts">
// Settings > Extras: whether Ovra says how much of the plan's usage windows
// is used: in Settings > Agents, and in a task near a limit. Off by default
// (owner: usage is opt-in).
import { agentPrefs } from "../agents/prefs.svelte";
</script>

<div class="xrow">
  <span class="text">
    <label for="plan-limits">Plan limits</label>
    <span class="hint" id="plan-limits-why">How much of your plan's 5-hour and weekly limits is used.</span>
  </span>
  <input
    id="plan-limits"
    type="checkbox"
    role="switch"
    bind:checked={agentPrefs.planLimits}
    aria-describedby="plan-limits-why"
    data-testid="plan-limits"
  />
</div>
