<script lang="ts">
// Settings > Agents: whether the task form offers "Plan first". Off by
// default, so the form stays as simple as it is.
import { agentPrefs } from "../agents/prefs.svelte";
</script>

<div class="xrow plan-first">
  <span class="text">
    <label for="agent-plan-first">Plan first</label>
    <span class="hint" id="agent-plan-first-why">Shows a plan and waits for your OK; until then each command asks.</span>
  </span>
  <input
    id="agent-plan-first"
    type="checkbox"
    role="switch"
    bind:checked={agentPrefs.planFirst}
    aria-describedby="agent-plan-first-why"
    data-testid="offer-plan-first"
  />
</div>
