<script lang="ts">
// The session passport under a task's Details: what the agent's process
// really ran with (Settings > Agents > Extra features turns it on).
import type { SessionPassport } from "../lib/protocol";
import { passportRows } from "./passport";

let { passport, changed, agent }: { passport: SessionPassport; changed: boolean; agent: string } = $props();
const rows = $derived(passportRows(passport, agent));
</script>

<dl class="passport" data-testid="agent-passport">
  {#each rows as row (row.label)}
    <div><dt>{row.label}</dt><dd>{row.value}</dd></div>
  {/each}
</dl>
{#if changed}<p class="changed">An earlier start of this session ran with other settings.</p>{/if}

<style>
  .passport {
    margin: var(--sp-1) 0 0;
    display: grid;
    gap: 2px;
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .passport div {
    display: flex;
    gap: var(--sp-2);
    min-width: 0;
  }
  dt {
    flex: none;
    min-width: 88px;
  }
  dd {
    margin: 0;
    min-width: 0;
    color: var(--text);
    overflow-wrap: anywhere;
  }
  .changed {
    margin: var(--sp-1) 0 0;
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
</style>
