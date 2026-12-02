<script lang="ts">
// Settings > Agents: whether a task's Details show its session passport
// (agents/Passport.svelte). Off by default: most people never need it.
import { agentPrefs } from "../agents/prefs.svelte";
</script>

<div class="xrow passport">
  <span class="text">
    <label for="agent-passport">What each session ran with</label>
    <span class="hint" id="agent-passport-why">Version, model, rules and MCP servers, under Details.</span>
  </span>
  <input
    id="agent-passport"
    type="checkbox"
    role="switch"
    bind:checked={agentPrefs.showPassport}
    aria-describedby="agent-passport-why"
    data-testid="show-passport"
  />
</div>
