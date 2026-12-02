<script lang="ts">
// Settings > Agents: whether the agents list shows each agent's memory and
// CPU. Off by default; why a worker waits shows either way.
import { agentPrefs } from "../agents/prefs.svelte";
</script>

<div class="xrow resources">
  <span class="text">
    <label for="agent-resources">Resource usage</label>
    <span class="hint" id="agent-resources-why">Memory and CPU for each task.</span>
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
