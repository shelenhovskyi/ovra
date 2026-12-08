<script lang="ts" generics="T">
// A scrollable table of fixed-height rows. Long lists render only the rows on
// screen (see lines.ts); rows must not wrap. Every rendered row carries its
// position (aria-rowindex of aria-rowcount), and keyboard scrolling announces
// which lines are on screen, so screen readers know how much there is.
// With `wrap`, a list short enough to draw whole (WRAP_MAX rows) wraps long
// rows instead; a longer one stays one line per row.
import type { Snippet } from "svelte";
import { shownWindow, visibleRange } from "./lines";

let {
  items,
  row,
  label,
  rowHeight = 22,
  testid,
  onkeydown,
  wrap = false,
}: {
  items: readonly T[];
  row: Snippet<[T, number]>;
  label: string;
  rowHeight?: number;
  testid?: string;
  onkeydown?: (event: KeyboardEvent) => void;
  wrap?: boolean;
} = $props();

const WRAP_MAX = 3000;
/** Every row drawn, each as tall as its text: no fixed heights to window by. */
const whole = $derived(wrap && items.length <= WRAP_MAX);

let viewport = $state<HTMLElement | null>(null);
let scrollTop = $state(0);
let height = $state(0);
let status = $state("");
let announceScroll = false;

/** What a pane around the list that scrolls it hides above it, and how much of it the screen can show. */
let shift = $state(0);
let cap = $state(typeof innerHeight === "number" ? innerHeight : 1000);
const range = $derived(visibleRange(items.length, scrollTop + shift, Math.min(height, cap), rowHeight));

/** The nearest box above `el` that scrolls it up and down. */
function scroller(el: HTMLElement): HTMLElement | null {
  for (let at = el.parentElement; at; at = at.parentElement)
    if (/auto|scroll/.test(getComputedStyle(at).overflowY)) return at;
  return null;
}

$effect(() => {
  const own = viewport;
  if (!own) return;
  const outer = scroller(own);
  const place = (): void => {
    const box = outer?.getBoundingClientRect();
    const next = shownWindow(
      own.getBoundingClientRect().top,
      box ? { top: box.top, height: box.height } : null,
      innerHeight,
    );
    shift = next.shift;
    cap = next.cap;
  };
  place();
  outer?.addEventListener("scroll", place, { passive: true });
  window.addEventListener("resize", place);
  return () => {
    outer?.removeEventListener("scroll", place);
    window.removeEventListener("resize", place);
  };
});
const from = $derived(whole ? 0 : range.start);
const shown = $derived(whole ? items : items.slice(range.start, range.end));

const SCROLL_KEYS = new Set(["PageUp", "PageDown", "Home", "End", "ArrowUp", "ArrowDown"]);

/** Scrolls so that row `index` is at the top. */
export function scrollToIndex(index: number): void {
  if (!viewport) return;
  const drawn = whole ? viewport.querySelector<HTMLElement>(`[aria-rowindex="${index + 1}"]`) : null;
  viewport.scrollTop = drawn ? drawn.offsetTop : index * rowHeight;
  scrollTop = viewport.scrollTop;
}

/** Moves keyboard focus to the list. */
export function focus(): void {
  viewport?.focus();
}

/** Says `message` through the list's polite live region. */
export function announce(message: string): void {
  status = message;
}

function onscroll() {
  if (!viewport) return;
  scrollTop = viewport.scrollTop;
  if (!announceScroll) return;
  announceScroll = false;
  const first = Math.min(items.length, Math.floor(scrollTop / rowHeight) + 1);
  const last = Math.min(items.length, Math.ceil((scrollTop + height) / rowHeight));
  status = `Lines ${first}–${Math.max(first, last)} of ${items.length}`;
}
</script>

<div class="lines">
  <!-- A focusable scroll region, so the keyboard can scroll it. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div
    class="viewport"
    class:whole
    role="table"
    aria-label={label}
    aria-rowcount={items.length}
    tabindex="0"
    data-testid={testid}
    bind:this={viewport}
    bind:clientHeight={height}
    {onscroll}
    onkeydown={(event) => {
      if (SCROLL_KEYS.has(event.key)) announceScroll = true;
      onkeydown?.(event);
    }}
  >
    <div
      class="sizer"
      style:height={whole ? null : `${items.length * rowHeight}px`}
      style:padding-top={whole ? null : `${range.start * rowHeight}px`}
      style:--row="{rowHeight}px"
    >
      {#each shown as item, i (from + i)}
        <div class="row" role="row" aria-rowindex={from + i + 1}>
          <div role="cell">{@render row(item, from + i)}</div>
        </div>
      {/each}
    </div>
  </div>
  <p class="visually-hidden" role="status">{status}</p>
</div>

<style>
  .lines {
    height: 100%;
    min-height: 0;
  }
  .viewport {
    height: 100%;
    overflow: auto;
    font-family: var(--mono);
    font-size: var(--fs-ui);
  }
  .viewport:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .sizer {
    box-sizing: border-box;
    min-width: 100%;
    width: max-content;
  }
  .row {
    height: var(--row);
    line-height: var(--row);
    white-space: pre;
    overflow: hidden;
  }
  .whole {
    /* Rows measure their place from the list itself. */
    position: relative;
  }
  .whole .sizer {
    width: 100%;
  }
  .whole .row {
    height: auto;
    min-height: var(--row);
    /* Rows far off screen skip layout and paint until scrolled near. */
    content-visibility: auto;
    contain-intrinsic-size: auto var(--row);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    margin: 0;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
