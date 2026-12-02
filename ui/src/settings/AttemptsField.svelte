<script lang="ts">
// Settings > Agents: whether the task form offers several attempts at one
// task. Off by default, so the form stays as simple as it is.
import { agentPrefs } from "../agents/prefs.svelte";
</script>

<div class="xrow attempts">
  <span class="text">
    <label for="agent-attempts">Several attempts</label>
    <span class="hint" id="agent-attempts-why">Up to 3 copies try the task; you keep the best.</span>
  </span>
  <input
    id="agent-attempts"
    type="checkbox"
    role="switch"
    bind:checked={agentPrefs.attempts}
    aria-describedby="agent-attempts-why"
    data-testid="offer-attempts"
  />
</div>
