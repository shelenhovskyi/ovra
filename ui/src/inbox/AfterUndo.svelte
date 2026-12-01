<script lang="ts">
// After "Undo these changes" on a task in this folder: one line that says
// the folder is back as it was, which files stayed because they changed
// after the task (the core never overwrites those), and "Put the changes
// back" while the core can still do that (review.undo_reject).

import type { ReviewItem } from "../lib/protocol";
import type { ReviewInbox } from "./reviews.svelte";

let { inbox, item }: { inbox: ReviewInbox; item: ReviewItem } = $props();

const busy = $derived(inbox.busy.includes(item.id));
/** Files the undo left alone, said only right after it, in this view. */
const left = $derived(
  inbox.outcome?.id === item.id && inbox.outcome.action === "rejected" ? inbox.outcome.conflicts : [],
);
const stayed = $derived(
  left.length === 0
    ? ""
    : left.length === 1
      ? ` ${left[0]} changed after the task, so it stays as it is.`
      : ` These changed after the task, so they stay as they are: ${left.join(", ")}.`,
);
let back = $state<HTMLButtonElement>();

// The decision bar that had focus is gone: focus goes on, not to the page.
$effect(() => {
  const active = document.activeElement;
  if (!active || active === document.body) back?.focus();
});
</script>

<div class="after" role="group" aria-label="After the undo" data-testid="after-undo">
  <p data-testid="after-undo-said">Undone. The files are back as they were before the task.{stayed}</p>
  {#if item.can_undo}
    <div class="row">
      <button
        bind:this={back}
        class="btn sm"
        type="button"
        data-testid="after-undo-redo"
        title="Puts the task's changes back. Files changed since stay as they are."
        aria-disabled={busy}
        onclick={() => {
          if (!busy) void inbox.undoReject(item.id);
        }}>Put the changes back</button
      >
    </div>
  {/if}
  {#if inbox.error}<p class="error" role="alert">{inbox.error}</p>{/if}
</div>

<style>
  .after {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  p {
    margin: 0;
    font-size: var(--fs-ui);
  }
  .error {
    color: var(--danger);
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-2);
  }
</style>
