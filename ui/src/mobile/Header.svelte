<script lang="ts">
// A screen's bar. A tab's screen has its title large on its own line, with an
// optional control beside it. A screen opened from a tab has a Back chevron
// (with what it goes back to, such as the project) and its control on the
// first line, then its title, wrapping rather than cut, and one status line.
// The connection state shows only when it is not open.
import type { Snippet } from "svelte";
import type { ConnectionStatus } from "../lib/transport";
import Icon from "../shell/Icon.svelte";
import { goBack } from "./nav";

let {
  title,
  status,
  retry,
  back,
  backLabel,
  sub,
  end,
}: {
  title: string;
  status: ConnectionStatus;
  /** Tries to reach the computer now. */
  retry?: () => void;
  /** Where Back goes; none on a tab's own screen. */
  back?: string;
  backLabel?: Snippet;
  sub?: Snippet;
  end?: Snippet;
} = $props();

// A phone keeps trying (socket.ts): it is never refused. Not connected, a
// tap tries at once instead of waiting for the next try.
const offline = $derived(
  status === "open" ? null : status === "connecting" ? "Connecting…" : "Not connected. Tap to try now",
);
</script>

<header class:pushed={!!back}>
  {#if back}
    <div class="line">
      <a class="back" href={back} onclick={(e) => goBack(history) && e.preventDefault()}><Icon name="chevron" /><span class="sr">Back{" "}</span>{#if backLabel}{@render backLabel()}{/if}</a>
      {#if end}<div class="end">{@render end()}</div>{/if}
    </div>
    <h1>{title}</h1>
  {:else}
    <div class="line">
      <h1>{title}</h1>
      {#if end}<div class="end">{@render end()}</div>{/if}
    </div>
  {/if}
  {#if sub}<p class="sub">{@render sub()}</p>{/if}
</header>
{#if offline && retry && status !== "connecting"}
  <button type="button" class="offline" data-testid="connection" onclick={retry}>{offline}</button>
{:else if offline}<p class="offline" role="status" data-testid="connection">{offline}</p>{/if}

<style>
  header {
    display: grid;
    gap: var(--sp-1);
  }
  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-3);
    min-height: 44px;
  }
  h1 {
    margin: 0;
    font: 700 1.75rem / 2.125rem var(--font);
    letter-spacing: -0.02em;
    overflow-wrap: anywhere;
  }
  .pushed h1 {
    font: 700 1.1875rem / 1.5rem var(--font);
    letter-spacing: 0;
    padding-inline: var(--sp-1);
  }
  .sub {
    margin: 0;
    padding-inline: var(--sp-1);
    font: 500 0.8125rem / 1.125rem var(--font);
    color: var(--text-2);
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
  }
  .back {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-2);
    min-height: 44px;
    margin-inline-start: calc(-1 * var(--sp-2));
    padding-inline: var(--sp-1) var(--sp-2);
    color: var(--accent);
    font: 500 0.9375rem / 1.25rem var(--font);
    text-decoration: none;
    min-width: 0;
  }
  .back :global(.icon) {
    transform: rotate(90deg);
    flex: none;
  }
  .end {
    display: flex;
    gap: var(--sp-2);
    flex: none;
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .offline {
    background: var(--warn-soft);
    color: var(--warn);
    padding: var(--sp-2) var(--sp-4);
    border-radius: var(--r-control);
    font: var(--t-small);
    margin: var(--sp-2) 0 0;
  }
  button.offline {
    display: block;
    width: 100%;
    min-height: 44px;
    border: 0;
    text-align: start;
    cursor: pointer;
  }
</style>
