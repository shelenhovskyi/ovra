<script lang="ts">
// A message's actions as Claude's own app shows them (owner, 2026-12-08): React, Reply, Copy and,
// on the person's own message, Edit and Go back to here (docs/specs/rewind.md), as icons in one small solid capsule over the message's top right corner, half above it, while
// the message is hovered or the capsule has focus. It takes no room of its own: its upper half
// lies in the room between messages, so it never covers another message's words. When the message
// came (`at`) stands first in it (SentAt).
import Icon from "../shell/Icon.svelte";
import CopyMessage from "./CopyMessage.svelte";
import type { SourceOf } from "./copy-menu";
import ReactButton from "./ReactButton.svelte";
import SentAt from "./SentAt.svelte";

let {
  sourceOf,
  onreact,
  onreply,
  onedit,
  onback,
  at,
  edited = false,
}: {
  sourceOf: SourceOf;
  at?: number | null;
  edited?: boolean;
  onreact?: (emoji: string) => void;
  onreply?: () => void;
  onedit?: () => void;
  onback?: () => void;
} = $props();

/** The capsule's own buttons, in order; not the reaction picker's. */
const ACTS = ["react", "reply", "copy", "edit", "back"].map((a) => `[data-testid="${a}-message"]`).join(",");
/** The letter that presses each, while the capsule has focus (round 13, 2A). */
const KEYS: Record<string, string> = {
  KeyR: "reply",
  KeyC: "copy",
  KeyE: "edit",
  KeyB: "back",
  Equal: "react",
  NumpadAdd: "react",
};

/**
 * One Tab stop per message (round 13, 2A): only one of the capsule's buttons is in the Tab order, ← and → move
 * between them, and R, C, E and + press Reply, Copy, Edit and React.
 */
function roving(bar: HTMLElement): () => void {
  const acts = () => [...bar.querySelectorAll<HTMLElement>(ACTS)];
  const keep = (on: HTMLElement | undefined) => {
    for (const b of acts()) b.tabIndex = b === on ? 0 : -1;
  };
  keep(acts()[0]);
  const focusin = (event: FocusEvent) => {
    const at = acts().find((b) => b === event.target);
    if (at) keep(at);
  };
  const keydown = (event: KeyboardEvent) => {
    const all = acts();
    const at = all.findIndex((b) => b === event.target);
    if (at < 0 || event.metaKey || event.ctrlKey || event.altKey) return;
    let next: HTMLElement | undefined;
    if (event.code === "ArrowRight" || event.code === "ArrowLeft")
      next = all[(at + (event.code === "ArrowRight" ? 1 : all.length - 1)) % all.length];
    else if (event.code === "Home") next = all[0];
    else if (event.code === "End") next = all.at(-1);
    const named = KEYS[event.code];
    if (named && (named !== "react" || event.code === "NumpadAdd" || event.shiftKey)) {
      const button = bar.querySelector<HTMLElement>(`[data-testid="${named}-message"]`);
      if (!button) return;
      event.preventDefault();
      button.focus();
      button.click();
      return;
    }
    if (!next) return;
    event.preventDefault();
    keep(next);
    next.focus();
  };
  bar.addEventListener("focusin", focusin);
  bar.addEventListener("keydown", keydown);
  return () => {
    bar.removeEventListener("focusin", focusin);
    bar.removeEventListener("keydown", keydown);
  };
}
</script>

<span class="bar" data-copy-skip data-testid="message-bar" role="toolbar" aria-label="Message" {@attach roving}>
  {#if at}<SentAt {at} {edited} />{/if}
  {#if onreact}<ReactButton onpick={onreact} />{/if}
  {#if onreply}
    <button
      type="button"
      class="btn quiet sm icon"
      data-find-skip
      data-testid="reply-message"
      title="Reply to this message (R)"
      aria-label="Reply"
      onclick={onreply}><Icon name="reply" small /></button
    >
  {/if}
  <CopyMessage {sourceOf} />
  {#if onedit}
    <button
      type="button"
      class="btn quiet sm icon"
      data-find-skip
      data-testid="edit-message"
      title="Edit this message (E)"
      aria-label="Edit"
      onclick={onedit}><Icon name="edited" small /></button
    >
  {/if}
  {#if onback}
    <!-- It asks nothing: the fold of the later messages has Undo. -->
    <button
      type="button"
      class="btn quiet sm icon"
      data-find-skip
      data-testid="back-message"
      title="Go back to here: files and conversation as before this message (B). Ignored files, such as node_modules, stay"
      aria-label="Go back to here"
      onclick={onback}><Icon name="again" small /></button
    >
  {/if}
</span>

<style>
  /* Its parent is the message, positioned. */
  .bar {
    --bar-pad: 3px;
    --bar-btn: var(--ctl-sm);
    position: absolute;
    top: calc(-1 * (var(--bar-btn) / 2 + var(--bar-pad)));
    right: 0;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: var(--bar-pad);
    background: var(--s2);
    border: 1px solid var(--separator);
    border-radius: var(--r-lg);
    box-shadow: var(--card-shadow);
    opacity: 0;
    pointer-events: none;
  }
  .bar :global(.btn) {
    width: var(--bar-btn);
    height: var(--bar-btn);
    border-radius: var(--r-sm);
  }
  .bar :global(.btn:hover:not(:disabled)) {
    background: var(--s4);
  }
  :global(:hover) > .bar,
  .bar:focus-within {
    opacity: 1;
    pointer-events: auto;
  }
  @media (forced-colors: active) {
    .bar {
      border-color: CanvasText;
    }
  }
</style>
