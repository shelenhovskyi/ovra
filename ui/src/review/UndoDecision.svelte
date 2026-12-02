<script lang="ts">
// Undo beside the state word in a task sheet's header (docs/specs/redesign-board.md,
// R4a): it takes back the last Keep (without a commit) or the Discard of a
// task in the person's folder. Never under where Keep was (ROUND-3 rule 1).
// The button goes once it worked, so it says what happened and hands the
// focus to the decision bar that is back, not to the page.
import { tick } from "svelte";
import { announce } from "../kit/announce.svelte";
import type { OpenReview } from "./open-review.svelte";

let { review }: { review: OpenReview } = $props();

let button = $state<HTMLButtonElement>();

async function undo(): Promise<void> {
  if (review.busy) return;
  const root = button?.closest("[data-testid=centre], [role=dialog], main") ?? document;
  if (!(await review.undo())) return;
  announce("Undone. The changes wait for your decision again.");
  await tick();
  root.querySelector<HTMLButtonElement>("[data-testid=review-decision] button:not([aria-disabled=true])")?.focus();
}
</script>

{#if review.undoable.length > 0}
  <button
    type="button"
    class="btn sm quiet"
    data-testid="review-undo"
    aria-disabled={review.busy}
    bind:this={button}
    onclick={() => void undo()}>Undo</button
  >
{/if}
