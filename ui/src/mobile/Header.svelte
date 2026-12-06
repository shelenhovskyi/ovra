<script lang="ts">
// A screen's title, with a round Back button on every screen but Home, an
// optional control at the end, and the connection state when it is not open.
import type { Snippet } from "svelte";
import type { ConnectionStatus } from "../lib/transport";
import Icon from "../shell/Icon.svelte";

let {
  title,
  status,
  back = true,
  end,
}: { title: string; status: ConnectionStatus; back?: boolean; end?: Snippet } = $props();

const offline = $derived(
  status === "open"
    ? null
    : status === "connecting"
      ? "Connecting…"
      : status === "refused"
        ? "Your computer refused. Reload to try again."
        : "Not connected. Trying again…",
);
</script>

<header>
  {#if back}<a class="btn icon back" href="#/" aria-label="Back"><Icon name="chevron" /></a>{/if}
  <h1 class:sub={back}>{title}</h1>
  {#if end}<div class="end">{@render end()}</div>{/if}
</header>
{#if offline}<p class="offline" role="status" data-testid="connection">{offline}</p>{/if}

<style>
  header {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-height: 48px;
    margin-bottom: var(--sp-3);
  }
  h1 {
    font: var(--t-title1);
    margin: 0;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* A screen's own name is short and always whole. */
  h1:not(.sub) {
    flex: none;
  }
  /* A task's title can be long: smaller, on up to two lines. */
  h1.sub {
    font: var(--t-title2);
    white-space: normal;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }
  .back {
    margin-inline-start: calc(-1 * var(--sp-2));
  }
  .back :global(.icon) {
    transform: rotate(90deg);
  }
  .end {
    margin-inline-start: auto;
    display: flex;
    gap: var(--sp-2);
    flex: none;
  }
  .offline {
    background: var(--warn-soft);
    color: var(--warn);
    padding: var(--sp-2) var(--sp-4);
    border-radius: var(--r-control);
    font: var(--t-small);
    margin: 0 0 var(--sp-3);
  }
</style>
