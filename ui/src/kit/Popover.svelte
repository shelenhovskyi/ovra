<script lang="ts" module>
/** The open popovers, the innermost last. */
const open: HTMLElement[] = [];

const TABBABLE =
  "a[href], button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex='-1'])";

/**
 * Makes everything but `node` and what holds it inert; returns the way back.
 * Live regions stay: what happens in a popover is still read out.
 */
function coverRest(node: HTMLElement): () => void {
  const covered: Element[] = [];
  for (let inside: Element = node; inside.parentElement && inside !== document.body; inside = inside.parentElement)
    for (const beside of inside.parentElement.children) {
      if (beside === inside || beside.hasAttribute("inert") || beside.hasAttribute("aria-live")) continue;
      beside.toggleAttribute("inert", true);
      covered.push(beside);
    }
  return () => {
    for (const element of covered) element.removeAttribute("inert");
  };
}
</script>

<script lang="ts">
// The surface and manners of everything that opens over the page for a
// moment: a menu, the "Needs you" list, a risk box. While it is drawn it has
// the focus and the rest of the window is inert (unless `modal` is false); Escape or a press outside
// asks to close the innermost one; Tab goes round inside it; closing gives
// the focus back to where it came from. It does not place itself: the caller's own element does.
import type { Snippet } from "svelte";

let {
  label,
  onclose,
  modal = true,
  around,
  children,
}: {
  label: string;
  onclose: () => void;
  /**
   * False for a list that only lies over the page (Needs you, Running now):
   * the page under it still scrolls, and a press outside closes it and does
   * what it pressed, as a macOS popover does (owner, 2026-12-08).
   */
  modal?: boolean;
  /** With `modal` false: what holds the popover and its button, whose presses the caller handles (the button toggles). */
  around?: HTMLElement;
  children: Snippet;
} = $props();

let node: HTMLDivElement;

const innermost = () => open.at(-1) === node;

/** On the popover and on the page, so it also works when the focus was lost with a removed button. */
function escape(event: KeyboardEvent): void {
  if (event.code !== "Escape" || event.defaultPrevented || !innermost()) return;
  event.preventDefault();
  onclose();
}

/** Tab past the last control goes back to the first, Shift+Tab before the first to the last. */
function cycle(event: KeyboardEvent): void {
  if (event.code !== "Tab" || event.defaultPrevented || !innermost()) return;
  const stops = [...node.querySelectorAll<HTMLElement>(TABBABLE)].filter((stop) => !stop.closest("[inert], [hidden]"));
  const [first, last] = [stops[0], stops.at(-1)];
  if (!first || !last) {
    event.preventDefault();
    return;
  }
  const at = document.activeElement;
  if (event.shiftKey && (at === first || at === node)) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && at === last) {
    event.preventDefault();
    first.focus();
  }
}

function pressOutside(event: PointerEvent): void {
  if (!innermost() || !(event.target instanceof Node)) return;
  if (node.contains(event.target) || (!modal && around?.contains(event.target))) return;
  onclose();
}

$effect(() => {
  const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  const uncover = modal ? coverRest(node) : () => {};
  open.push(node);
  // A box to type in is what such a popover is for: its field takes the focus before a "+" or a chip.
  (node.querySelector<HTMLElement>("textarea:not(:disabled)") ?? node.querySelector<HTMLElement>(TABBABLE) ?? node).focus();
  document.addEventListener("keydown", escape);
  document.addEventListener("pointerdown", pressOutside, true);
  return () => {
    document.removeEventListener("keydown", escape);
    document.removeEventListener("pointerdown", pressOutside, true);
    open.splice(open.indexOf(node), 1);
    uncover();
    // Not when the answer already put the focus somewhere of its own (a result line).
    const focus = document.activeElement;
    if (!focus || focus === document.body || node.contains(focus)) opener?.focus();
  };
});
</script>

<div class="popover" role="dialog" aria-label={label} tabindex="-1" bind:this={node} onkeydown={(event) => {
    escape(event);
    cycle(event);
  }}>
  {@render children()}
</div>

<style>
  .popover {
    /* A long one's room at its end (--end-room, set by scrollEnd on the place that scrolls it). */
    padding: var(--sp-2) var(--sp-2) calc(var(--sp-2) + var(--end-room, 0px));
    border-radius: var(--r-md);
    background: var(--menu);
    --btn: var(--btn-menu);
    --btn-h: var(--btn-menu-h);
    backdrop-filter: var(--menu-blur);
    box-shadow: var(--card-shadow);
    animation: pop-in var(--dur-2) var(--ease-out);
    transform-origin: top;
  }
  @keyframes pop-in {
    from {
      opacity: 0;
      transform: translateY(calc(-1 * var(--sp-1))) scale(0.97);
    }
  }
  .popover:focus {
    outline: 0;
  }
</style>
