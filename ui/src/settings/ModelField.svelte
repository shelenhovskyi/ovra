<script lang="ts">
// Settings > Agents: whether the task form offers a model for Claude. Off by
// default, so the form stays as simple as it is.
import { agentPrefs } from "../agents/prefs.svelte";
</script>

<div class="xrow model">
  <span class="text">
    <label for="agent-model">Choose the model</label>
    <span class="hint" id="agent-model-why">Opus, Sonnet or Haiku for each task.</span>
  </span>
  <input
    id="agent-model"
    type="checkbox"
    role="switch"
    bind:checked={agentPrefs.pickModel}
    aria-describedby="agent-model-why"
    data-testid="offer-model"
  />
</div>
