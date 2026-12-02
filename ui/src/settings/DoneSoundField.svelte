<script lang="ts">
// Settings > Notifications: a short sound when a task is done. Off by
// default: sounds distract. Turning it on plays it once, so the person
// knows what to listen for.
import { agentPrefs } from "../agents/prefs.svelte";
import { doneSound } from "../notify/sound";

function onchange(event: Event & { currentTarget: HTMLInputElement }) {
  agentPrefs.doneSound = event.currentTarget.checked;
  if (agentPrefs.doneSound) doneSound.play();
}
</script>

<div class="xrow sound">
  <span class="text">
    <label for="done-sound">Play a sound when a task is done</label>
    <span class="hint" id="done-sound-why">Also while Ovra is in front.</span>
  </span>
  <input
    id="done-sound"
    type="checkbox"
    role="switch"
    checked={agentPrefs.doneSound}
    {onchange}
    aria-describedby="done-sound-why"
    data-testid="done-sound"
  />
</div>
