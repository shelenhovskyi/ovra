<script lang="ts">
// Settings > Extras: whether a Claude task's reply box shows how full its
// context is, as a ring. Off by default (owner: usage is opt-in).
import { agentPrefs } from "../agents/prefs.svelte";
</script>

<div class="xrow">
  <span class="text">
    <label for="context-meter">Context meter</label>
    <span class="hint" id="context-meter-why">How full each task's context is, and what fills it.</span>
  </span>
  <input
    id="context-meter"
    type="checkbox"
    role="switch"
    bind:checked={agentPrefs.contextMeter}
    aria-describedby="context-meter-why"
    data-testid="context-meter"
  />
</div>
