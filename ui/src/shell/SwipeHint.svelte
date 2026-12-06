<script lang="ts">
// While two fingers swipe sideways, an arrow comes in at the window's edge
// that way and fills as the swipe nears going back or forward
// (./go-back.svelte.ts); only when there is somewhere to go.
import { swipeHint } from "./go-back.svelte";
import Icon from "./Icon.svelte";

const now = $derived(swipeHint.now);
</script>

{#if now}
  <div
    class="hint"
    class:forward={now.direction === "forward"}
    class:ready={now.amount >= 1}
    style:--amount={now.amount}
    aria-hidden="true"
    data-testid="swipe-hint"
  >
    <Icon name={now.direction === "back" ? "chevron-left" : "chevron-right"} />
  </div>
{/if}

<style>
  .hint {
    position: fixed;
    top: 50%;
    left: 0;
    z-index: 50;
    display: grid;
    place-items: center;
    width: var(--ctl);
    height: var(--ctl);
    border-radius: 50%;
    background: var(--s2);
    color: var(--text-2);
    box-shadow: var(--shadow);
    opacity: var(--amount);
    transform: translate(calc(-100% + var(--amount) * (100% + var(--sp-3))), -50%);
    pointer-events: none;
  }
  .hint.forward {
    left: auto;
    right: 0;
    transform: translate(calc(100% - var(--amount) * (100% + var(--sp-3))), -50%);
  }
  .hint.ready {
    background: var(--accent);
    color: var(--accent-ink);
  }
</style>
