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
    margin-top: var(--sp-5);
  }
  h3 {
    margin: 0 0 var(--sp-2) var(--sp-1);
    font: var(--t-small);
    font-weight: 600;
    color: var(--text-2);
  }
  /* An island of rows (Settings B): a hairline between rows, the whole row opens its pane. */
  .rows {
    margin: 0;
    padding: 0;
    list-style: none;
    background: var(--s2);
    border-radius: var(--r-md);
  }
  li + li button {
    border-top: 1px solid var(--separator);
  }
  li:first-child button {
    border-radius: var(--r-md) var(--r-md) 0 0;
  }
  li:last-child button {
    border-radius: 0 0 var(--r-md) var(--r-md);
  }
  li:only-child button {
    border-radius: var(--r-md);
  }
  button {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    width: 100%;
    min-height: 44px;
    padding: var(--sp-2) var(--sp-4);
    font: var(--t-body);
    text-align: left;
    color: var(--text);
    background: transparent;
    border: 0;
    border-radius: 0;
    cursor: default;
  }
  button:hover {
    background: var(--sel-focus);
  }
  button > :global(.icon) {
    flex: none;
    color: var(--text-3);
  }
  .text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }
  .line {
    color: var(--text-2);
    font: var(--t-caption);
    font-weight: 400;
  }
  @media (forced-colors: active) {
    .rows {
      border: 1px solid CanvasText;
    }
  }
</style>
