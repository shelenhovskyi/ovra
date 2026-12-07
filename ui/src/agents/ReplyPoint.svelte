<script lang="ts">
// Reply to a part of what an agent said (quote.ts, variant B): a small
// Reply arrow beside the list item under the pointer (one question of a
// Needs you list), and a Reply pill over words selected in an agent's text.
// Both float over `root`, drawn only while they apply; the message's own
// Reply button is the way for the keyboard. The arrow never covers words:
// while this is mounted, every list in an agent's text keeps a gutter on its
// right (`data-reply-items` on `root`), and the arrow is drawn in it, level
// with the item's first line (the owner saw it over a line's end twice).
import Icon from "../shell/Icon.svelte";

let { root, onreply }: { root: HTMLElement | null | undefined; onreply: (quote: string) => void } = $props();

const AGENT_TEXT = '[data-testid="agent-text"]';

/** The list item under the pointer, and where its arrow goes (viewport px). */
let item = $state<{ el: HTMLElement; top: number; left: number } | null>(null);
/** Words selected in an agent's text, and where their pill goes. */
let chosen = $state<{ text: string; top: number; left: number } | null>(null);
let arrow = $state<HTMLButtonElement>();

function itemAt(target: EventTarget | null): HTMLElement | null {
  if (!(target instanceof Element) || !root) return null;
  const li = target.closest<HTMLElement>(`${AGENT_TEXT} li`);
  return li && root.contains(li) ? li : null;
}

/** In the gutter of the item's outermost list, centred on the item's first line. */
function place(el: HTMLElement): { top: number; left: number } {
  let list: Element | null = el.parentElement;
  for (let up = list?.parentElement?.closest("li")?.parentElement; up?.closest(AGENT_TEXT); ) {
    list = up;
    up = up.parentElement?.closest("li")?.parentElement;
  }
  const line = Number.parseFloat(getComputedStyle(el).lineHeight);
  const box = el.getBoundingClientRect();
  return {
    top: box.top + (Number.isFinite(line) ? line / 2 : 0),
    left: (list ?? el).getBoundingClientRect().right,
  };
}

/** The selection's words when it lies within one agent's text in `root`. */
function selected(): { text: string; top: number; left: number } | null {
  const selection = window.getSelection();
  if (!root || !selection || selection.isCollapsed || selection.rangeCount === 0) return null;
  const text = selection.toString().trim();
  const range = selection.getRangeAt(0);
  const start = range.startContainer.parentElement?.closest(AGENT_TEXT);
  const end = range.endContainer.parentElement?.closest(AGENT_TEXT);
  if (!text || !start || start !== end || !root.contains(start)) return null;
  const box = range.getBoundingClientRect();
  return { text, top: box.top, left: box.left + box.width / 2 };
}

$effect(() => {
  const here = root;
  if (!here) return;
  here.toggleAttribute("data-reply-items", true);
  const over = (event: PointerEvent) => {
    const li = itemAt(event.target);
    if (li) item = { el: li, ...place(li) };
  };
  const out = (event: PointerEvent) => {
    const next = event.relatedTarget;
    if (next === arrow || (next instanceof Node && arrow?.contains(next))) return;
    if (!itemAt(next)) item = null;
  };
  const pick = () => {
    // The selection is final once the press or key that made it ends.
    requestAnimationFrame(() => (chosen = selected()));
  };
  const hide = () => {
    item = null;
    chosen = null;
  };
  const changed = () => {
    if (chosen && window.getSelection()?.isCollapsed) chosen = null;
  };
  here.addEventListener("pointerover", over);
  here.addEventListener("pointerout", out);
  here.addEventListener("pointerup", pick);
  here.addEventListener("keyup", pick);
  // Whatever scrolls the text (the log, or a page around it) moves it from under them.
  document.addEventListener("scroll", hide, { capture: true, passive: true });
  document.addEventListener("selectionchange", changed);
  return () => {
    here.removeEventListener("pointerover", over);
    here.removeEventListener("pointerout", out);
    here.removeEventListener("pointerup", pick);
    here.removeEventListener("keyup", pick);
    document.removeEventListener("scroll", hide, { capture: true });
    document.removeEventListener("selectionchange", changed);
    here.removeAttribute("data-reply-items");
  };
});

function replyItem(): void {
  if (!item) return;
  const copy = item.el.cloneNode(true) as HTMLElement;
  // A nested list is its own items.
  for (const nested of copy.querySelectorAll("ul, ol, [data-find-skip]")) nested.remove();
  onreply(copy.textContent ?? "");
  item = null;
}

function replySelection(): void {
  if (!chosen) return;
  onreply(chosen.text);
  chosen = null;
  window.getSelection()?.removeAllRanges();
}
</script>

{#if chosen}
  <!-- Pressed with the mouse down, so the selection stays until it is taken. -->
  <button
    type="button"
    class="btn sm float pill"
    style:top="{chosen.top}px"
    style:left="{chosen.left}px"
    data-testid="reply-selection"
    onpointerdown={(event) => event.preventDefault()}
    onclick={replySelection}><Icon name="reply" small />Reply</button
  >
{:else if item}
  <button
    bind:this={arrow}
    type="button"
    class="btn quiet icon sm float arrow"
    style:top="{item.top}px"
    style:left="{item.left}px"
    aria-label="Reply to this"
    title="Reply to this"
    data-testid="reply-item"
    onpointerleave={(event) => {
      if (!itemAt(event.relatedTarget)) item = null;
    }}
    onclick={replyItem}><Icon name="reply" small /></button
  >
{/if}

<style>
  .float {
    position: fixed;
    z-index: 5;
    background: var(--s2);
    box-shadow: 0 0 0 1px var(--separator);
  }
  .pill {
    gap: var(--sp-1);
    transform: translate(-50%, calc(-100% - var(--sp-1)));
    box-shadow: var(--shadow);
  }
  /* Right-aligned in the list's gutter, centred on the item's first line. */
  .arrow {
    transform: translate(-100%, -50%);
  }
  /* The gutter: lists' words stop short of the arrow's room (nested lists sit inside it). */
  :global([data-reply-items] [data-testid="agent-text"] :is(ul, ol):not([data-testid="agent-text"] li *)) {
    padding-right: calc(var(--ctl-sm) + var(--sp-1));
  }
</style>
