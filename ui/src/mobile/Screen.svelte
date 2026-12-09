<script lang="ts">
// One phone screen: its bar stays at the top, what is under it scrolls on its
// own, and an optional foot (a reply box) stays at the bottom above the home
// bar and the keyboard. A conversation (`stick`) opens at its newest line and
// follows new ones while the person is at the bottom, unless something in it
// waits for the person (`start`): then it opens there (round 13, 4A).
import type { Snippet } from "svelte";
import { followEnd } from "../kit/follow-end";

let {
  top,
  children,
  foot,
  stick = false,
  start,
}: {
  top: Snippet;
  children: Snippet;
  foot?: Snippet;
  stick?: boolean;
  /** What the screen opens at instead of its end, when there is one: the first card that waits for the person. */
  start?: (inner: HTMLElement) => HTMLElement | null;
} = $props();

let body = $state<HTMLElement>();
let inner = $state<HTMLElement>();
$effect(() => {
  if (!stick || !body || !inner) return;
  const box = body;
  // Follows the end until the person moves up (a finger, wheel or keys), again once back at the end.
  const follower = followEnd(box);
  const first = start?.(inner);
  if (first) {
    follower.stop();
    box.scrollTop += first.getBoundingClientRect().top - box.getBoundingClientRect().top;
  } else follower.toEnd();
  if (typeof ResizeObserver === "undefined") return () => follower.destroy();
  const follow = new ResizeObserver(() => follower.keep());
  follow.observe(inner);
  follow.observe(box);
  return () => {
    follow.disconnect();
    follower.destroy();
  };
});
</script>

<div class="screen">
  <div class="top">{@render top()}</div>
  <div class="body" bind:this={body} data-testid="screen-body">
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
    padding: var(--sp-4) var(--pad-panel) var(--scroll-end);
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
    padding-bottom: calc(var(--scroll-end) + env(safe-area-inset-bottom, 0px));
  }
</style>
