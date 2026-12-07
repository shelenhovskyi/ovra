<script lang="ts">
// One phone screen: its bar stays at the top, what is under it scrolls on its
// own, and an optional foot (a reply box) stays at the bottom above the home
// bar and the keyboard. A conversation (`stick`) opens at its newest line and
// follows new ones while the person is at the bottom.
import type { Snippet } from "svelte";

let {
  top,
  children,
  foot,
  stick = false,
}: { top: Snippet; children: Snippet; foot?: Snippet; stick?: boolean } = $props();

let body = $state<HTMLElement>();
let inner = $state<HTMLElement>();
/** Within this many px of the end counts as at the end. */
const NEAR = 48;
let atEnd = true;

function onscroll(): void {
  if (body) atEnd = body.scrollHeight - body.scrollTop - body.clientHeight < NEAR;
}

$effect(() => {
  if (!stick || !body || !inner) return;
  const box = body;
  box.scrollTop = box.scrollHeight;
  if (typeof ResizeObserver === "undefined") return;
  const follow = new ResizeObserver(() => {
    if (atEnd) box.scrollTop = box.scrollHeight;
  });
  follow.observe(inner);
  follow.observe(box);
  return () => follow.disconnect();
});
</script>

<div class="screen">
  <div class="top">{@render top()}</div>
  <div class="body" bind:this={body} {onscroll} data-testid="screen-body">
    <div class="inner" bind:this={inner}>{@render children()}</div>
  </div>
  {#if foot}<div class="foot">{@render foot()}</div>{/if}
</div>

<style>
  .screen {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
  }
  .top {
    flex: none;
    padding: max(var(--sp-2), env(safe-area-inset-top)) var(--sp-4) var(--sp-2);
    background: var(--s0);
    border-bottom: 1px solid var(--separator);
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    -webkit-overflow-scrolling: touch;
  }
  .inner {
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
    /* The last block ends well clear of the tab bar or reply box under it. */
    padding: var(--sp-4) var(--pad-panel) var(--sp-6);
  }
  .foot {
    flex: none;
    padding: var(--sp-3) var(--sp-4);
    background: var(--s0);
    border-top: 1px solid var(--separator);
  }
  /* The last thing on the page keeps clear of the home bar; a tab bar under it does that itself. */
  .screen:last-child .foot {
    padding-bottom: max(var(--sp-3), env(safe-area-inset-bottom));
  }
  .screen:last-child:not(:has(.foot)) .inner {
    padding-bottom: calc(var(--sp-6) + env(safe-area-inset-bottom, 0px));
  }
</style>
