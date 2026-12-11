<script lang="ts">
// After Clean up: each task whose copy stayed, with why. With `open`, a
// task's name opens it.
import Cut from "../kit/Cut.svelte";
import type { KeptCopy, SessionId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { keptWords } from "./kept-copies";
import { agentSessions } from "./sessions.svelte";

const { transport, kept, open }: { transport: Transport; kept: KeptCopy[]; open?: (session: SessionId) => void } =
  $props();

const sessions = $derived(agentSessions(transport));
</script>

<ul class="kept" data-testid="copies-kept" aria-label="Copies kept">
  {#each kept as k (k.task)}
    <li>
      {#if open}<button type="button" class="go" onclick={() => open(k.coordinator)}
          ><Cut text={sessions.name(k.coordinator)} /></button
        >{:else}<span class="name"><Cut text={sessions.name(k.coordinator)} /></span>{/if}<span class="why"
        >{keptWords(k.why)}</span
      >
    </li>
  {/each}
</ul>

<style>
  .kept {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin: 0;
    padding: 0;
    list-style: none;
    font: var(--t-small);
  }
  li {
    display: flex;
    gap: var(--sp-3);
    align-items: baseline;
    min-width: 0;
  }
  .name,
  .go {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 50%;
    color: var(--text);
  }
  .go {
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .go:hover {
    text-decoration: underline;
  }
  .why {
    flex: 1;
    min-width: 0;
    color: var(--text-2);
  }
</style>
