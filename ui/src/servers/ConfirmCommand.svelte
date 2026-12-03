<script lang="ts">
// A start without a sandbox waits here (ProjectServers.confirming): the
// definition from `.ovra/servers.json`, a file agents can write, runs on this
// computer as the person, so a new or changed one is shown once first.
import type { ProjectServers } from "./servers.svelte";

let { servers }: { servers: ProjectServers } = $props();

const waiting = $derived(servers.confirming);
const env = $derived(Object.entries(waiting?.definition.env ?? {}));
</script>

{#if waiting}
  {@const def = waiting.definition}
  <div class="confirm" role="group" aria-label="Run {def.name}?" data-testid="servers-confirm">
    <p>{def.name} runs on this computer as you, without a sandbox:</p>
    <pre>{def.command.join(" ")}</pre>
    {#if def.cwd || env.length > 0}
      <p class="muted">
        {#if def.cwd}In {def.cwd}.{/if}
        {#each env as [name, value] (name)}<code>{name}={value}</code>{" "}{/each}
      </p>
    {/if}
    <div class="row">
      <button type="button" class="btn primary sm" onclick={() => void servers.confirm()}>Run</button>
      <button type="button" class="btn sm" onclick={() => (servers.confirming = null)}>Cancel</button>
    </div>
  </div>
{/if}

<style>
  .confirm {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding: var(--sp-3);
    background: var(--warn-soft);
    border-radius: var(--r-xs);
  }
  p {
    margin: 0;
  }
  pre {
    margin: 0;
    font: var(--t-small);
    font-family: var(--mono);
    white-space: pre-wrap;
    word-break: break-all;
  }
  .muted {
    color: var(--text-2);
    font: var(--t-small);
  }
  .row {
    display: flex;
    gap: var(--btn-gap);
  }
</style>
