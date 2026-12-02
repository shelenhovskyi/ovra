<script lang="ts">
// Settings > Agents: whether Reviews offers a second opinion from another
// agent (`docs/specs/second-opinion.md`). Off by default, so Reviews stays
// as simple as it is.
import { agentPrefs } from "../agents/prefs.svelte";
</script>

<div class="xrow second-opinion">
  <span class="text">
    <label for="agent-second-opinion">Second opinion</label>
    <span class="hint" id="agent-second-opinion-why">Another agent reads the changes and lists problems.</span>
  </span>
  <input
    id="agent-second-opinion"
    type="checkbox"
    role="switch"
    bind:checked={agentPrefs.secondOpinion}
    aria-describedby="agent-second-opinion-why"
    data-testid="offer-second-opinion"
  />
</div>
