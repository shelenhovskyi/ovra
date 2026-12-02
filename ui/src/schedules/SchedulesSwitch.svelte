<script lang="ts">
// Settings > Agents: whether schedules start agents by themselves (ADR
// 0017). Off by default; on, each project's Settings get a Schedules pane.
import { CoreError } from "../lib/transport";
import { openSettings } from "../settings/commands";
import { useOvra } from "../shell/context";
import { schedules } from "./schedules.svelte";

const { transport, workspace } = useOvra();
const store = schedules(transport);
let error = $state<string | null>(null);

async function toggle(input: HTMLInputElement): Promise<void> {
  error = null;
  try {
    await store.setOn(input.checked);
  } catch (err) {
    error = err instanceof CoreError ? err.error.message : String(err);
    input.checked = store.on === true;
  }
}
</script>

{#if store.on !== null}
  <div class="xrow schedules-switch">
    <span class="text">
      <label for="schedules-switch">Scheduled tasks</label>
      <span class="hint" id="schedules-switch-why">
        Tasks start by themselves at times you set, while Ovra is open, and use your Claude limits.
        {#if store.on && workspace.project}
          <button type="button" class="link" onclick={() => openSettings("schedules")}>Set up schedules</button>
        {/if}
      </span>
    </span>
    <input
      id="schedules-switch"
      type="checkbox"
      role="switch"
      checked={store.on}
      aria-describedby="schedules-switch-why"
      data-testid="schedules-switch"
      onchange={(e) => void toggle(e.currentTarget)}
    />
    {#if error}<p class="error" role="alert">{error}</p>{/if}
  </div>
{/if}

<style>
  .link {
    padding: 0;
    font: inherit;
    color: var(--accent);
    background: none;
    border: 0;
    cursor: pointer;
  }
  .link:hover {
    text-decoration: underline;
  }
  .error {
    margin: 0;
    color: var(--danger);
  }
</style>
