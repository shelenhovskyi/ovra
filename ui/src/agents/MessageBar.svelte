<script lang="ts">
// A message's actions as Claude's own app shows them (owner, 2026-12-08): React, Reply, Copy and,
// on the person's own message, Edit, as icons in one small solid capsule over the message's top right corner, half above it, while
// the message is hovered or the capsule has focus. It takes no room of its own: its upper half
// lies in the room between messages, so it never covers another message's words.
import Icon from "../shell/Icon.svelte";
import CopyMessage from "./CopyMessage.svelte";
import type { SourceOf } from "./copy-menu";
import ReactButton from "./ReactButton.svelte";

let {
  sourceOf,
  onreact,
  onreply,
  onedit,
}: {
  sourceOf: SourceOf;
  onreact?: (emoji: string) => void;
  onreply?: () => void;
  onedit?: () => void;
} = $props();
</script>

<span class="bar" data-copy-skip data-testid="message-bar">
  {#if onreact}<ReactButton onpick={onreact} />{/if}
  {#if onreply}
    <button
      type="button"
      class="btn quiet sm icon"
      data-find-skip
      data-testid="reply-message"
      title="Reply to this message"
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
      title="Edit this message"
      aria-label="Edit"
      onclick={onedit}><Icon name="edited" small /></button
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
