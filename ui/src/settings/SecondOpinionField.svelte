<script lang="ts">
// Settings > Agents: whether Reviews offers a second opinion from another
// agent (`docs/specs/second-opinion.md`). Off by default, so Reviews stays
// as simple as it is.
import { agentPrefs } from "../agents/prefs.svelte";
</script>

<div class="second-opinion">
  <label class="check">
    <input
      type="checkbox"
      role="switch"
      bind:checked={agentPrefs.secondOpinion}
      aria-describedby="agent-second-opinion-why"
      data-testid="offer-second-opinion"
    />
    Second opinion in Reviews
  </label>
  <p class="hint" id="agent-second-opinion-why">
    Another agent reads the changes and lists problems. It changes nothing.
  </p>
</div>

<style>
  .second-opinion {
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
