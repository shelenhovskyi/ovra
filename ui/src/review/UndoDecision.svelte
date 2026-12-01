<script lang="ts">
// Undo beside the state word in a task sheet's header (docs/specs/redesign-board.md,
// R4a): it takes back the last Keep (without a commit) or the Discard of a
// task in the person's folder. Never under where Keep was (ROUND-3 rule 1).
import type { OpenReview } from "./open-review.svelte";

let { review }: { review: OpenReview } = $props();
</script>

{#if review.undoable.length > 0}
  <button
    type="button"
    class="btn sm quiet"
    data-testid="review-undo"
    aria-disabled={review.busy}
    onclick={() => !review.busy && void review.undo()}>Undo</button
  >
{/if}
