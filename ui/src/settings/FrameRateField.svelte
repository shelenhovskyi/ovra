<script lang="ts">
// Settings > Extras: a corner readout of the window's frame rate, for checking
// smoothness where there is no Web Inspector. Off by default.
import { agentPrefs } from "../agents/prefs.svelte";
</script>

<div class="xrow">
  <span class="text">
    <label for="frame-rate">Frame rate</label>
    <span class="hint" id="frame-rate-why">Frames a second and the slowest frame, in the window's corner.</span>
  </span>
  <input
    id="frame-rate"
    type="checkbox"
    role="switch"
    bind:checked={agentPrefs.frameRate}
    aria-describedby="frame-rate-why"
    data-testid="frame-rate-switch"
  />
</div>
