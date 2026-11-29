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

<div class="sound">
  <label class="check">
    <input
      type="checkbox"
      role="switch"
      checked={agentPrefs.doneSound}
      {onchange}
      aria-describedby="done-sound-why"
      data-testid="done-sound"
    />
    Play a sound when a task is done
  </label>
  <p class="hint" id="done-sound-why">Also while Ovra is in front.</p>
</div>

<style>
  .sound {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    max-width: 480px;
    margin-top: var(--sp-3);
  }
  .check {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
  }
  .hint {
    margin: 0;
    font: var(--t-small);
    color: var(--text-2);
  }
</style>
