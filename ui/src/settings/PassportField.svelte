<script lang="ts">
// Settings > Agents: whether a task's Details show its session passport
// (agents/Passport.svelte). Off by default: most people never need it.
import { agentPrefs } from "../agents/prefs.svelte";
</script>

<div class="passport">
  <label class="check">
    <input
      type="checkbox"
      role="switch"
      bind:checked={agentPrefs.showPassport}
      aria-describedby="agent-passport-why"
      data-testid="show-passport"
    />
    Show what each session ran with
  </label>
  <p class="hint" id="agent-passport-why">
    Agent version, model, rule files and MCP servers, under a task's Details.
  </p>
</div>

<style>
  .passport {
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
