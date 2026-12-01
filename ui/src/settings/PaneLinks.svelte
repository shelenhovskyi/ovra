<script lang="ts">
// A group page's rows that open the panes under it (the board's Settings):
// each row says what the pane is and what it does, the whole row opens it.
import Icon from "../shell/Icon.svelte";
import type { Pane, PaneId } from "./panes.svelte";

const { panes, onopen, label }: { panes: Pane[]; onopen: (id: PaneId) => void; label?: string } = $props();
</script>

{#if panes.length > 0}
  <section class="links">
    {#if label}<h3>{label}</h3>{/if}
    <ul class="rows">
      {#each panes as pane (pane.id)}
        <li>
          <button type="button" onclick={() => onopen(pane.id)} data-testid={`open-${pane.id}`}
            ><span class="text"><span class="name">{pane.title}</span><span class="line">{pane.line}</span></span
            ><Icon name="chevron-right" small /></button
          >
        </li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  .links:not(:first-child) {
    margin-top: var(--sp-4);
  }
  h3 {
    margin: 0 0 var(--sp-2);
    font: var(--t-small);
    font-weight: 600;
    color: var(--text-2);
  }
  .rows {
    margin: 0;
    padding: var(--sp-1);
    list-style: none;
    background: var(--s1);
    border-radius: var(--r-lg);
    box-shadow: 0 0 0 1px var(--separator);
  }
  button {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    width: 100%;
    padding: var(--sp-2) var(--sp-3);
    font: var(--t-small);
    text-align: left;
    color: var(--text);
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: default;
  }
  button:hover {
    background: var(--s3);
  }
  button > :global(.icon) {
    flex: none;
    color: var(--text-2);
  }
  .text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }
  .name {
    font-weight: 500;
  }
  .line {
    color: var(--text-2);
  }
</style>
