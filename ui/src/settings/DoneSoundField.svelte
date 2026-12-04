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
    <label for="done-sound" title="Also while Ovra is in front">Play a sound when a task is done</label>
  </span>
  <input
    id="done-sound"
    type="checkbox"
    role="switch"
    checked={agentPrefs.doneSound}
    {onchange}
    data-testid="done-sound"
  />
</div>
