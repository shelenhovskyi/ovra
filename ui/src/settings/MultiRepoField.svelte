<script lang="ts">
// Settings > Agents: whether the task form offers other repositories to
// change in the same task. Off by default, so the form stays as simple as it is.
import { agentPrefs } from "../agents/prefs.svelte";
</script>

<div class="xrow multi-repo">
  <span class="text">
    <label for="agent-multi-repo">Other repositories too</label>
    <span class="hint" id="agent-multi-repo-why">A task can also change up to 3 other projects.</span>
  </span>
  <input
    id="agent-multi-repo"
    type="checkbox"
    role="switch"
    bind:checked={agentPrefs.multiRepo}
    aria-describedby="agent-multi-repo-why"
    data-testid="offer-multi-repo"
  />
</div>
