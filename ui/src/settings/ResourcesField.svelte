<script lang="ts">
// Settings > Agents: whether the agents list shows each agent's memory and
// CPU, and each turn's tokens or cost. Off by default (owner: usage is
// opt-in); why a worker waits shows either way.
import { agentPrefs } from "../agents/prefs.svelte";
</script>

<div class="xrow resources">
  <span class="text">
    <label for="agent-resources">Resource usage</label>
    <span class="hint" id="agent-resources-why">Memory and CPU for each task, and what each turn used.</span>
  </span>
  <input
    id="agent-resources"
    type="checkbox"
    role="switch"
    bind:checked={agentPrefs.showResources}
    aria-describedby="agent-resources-why"
    data-testid="show-resources"
  />
</div>
