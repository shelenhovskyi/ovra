<script lang="ts" module>
import { tick } from "svelte";
import { announce } from "../kit/announce.svelte";
import type { OpenReview } from "./open-review.svelte";

/**
 * Takes back the last Keep or Discard, says so and hands the focus to the
 * decision bar that is back, in the page or dialog `from` sits in.
 */
export async function undoDecision(review: OpenReview, from: Element | null | undefined): Promise<void> {
  if (review.busy) return;
  const root = from?.closest("[data-testid=centre], [role=dialog], main") ?? document;
  if (!(await review.undo())) return;
  announce("Undone. The changes wait for your decision again.");
  await tick();
  root.querySelector<HTMLButtonElement>("[data-testid=review-decision] button:not([aria-disabled=true])")?.focus();
}
</script>

<script lang="ts">
// Undo beside the state word in a task sheet's header (docs/specs/redesign-board.md,
// R4a): it takes back the last Keep (without a commit) or the Discard of a
// task in the person's folder, in the Coordinator conversation's rows; a task's
// page has the same two in its More menu. Never under where Keep was (ROUND-3 rule 1).
// The button goes once it worked, so it says what happened and hands the
// focus to the decision bar that is back, not to the page. A keep's Undo lasts
// until its files are committed; Commit… beside it opens the project's Git.
// After a Discard, Start again beside it opens the new-task box with the task's
// first ask and run settings (agents/start-again.ts).
import { startAgainFrom } from "../agents/start-again";
import { offerUndo } from "../kit/app-undo";
import { useOvra } from "../shell/context";
import { keptWhere } from "./open-review.svelte";

let {
  review,
  commit = true,
}: {
  review: OpenReview;
  /** Commit… beside Undo; a task's page keeps it in More, its header shows the state and Undo only (owner, 2026-12-06). */
  commit?: boolean;
} = $props();

const { transport, workspace } = useOvra();
const kept = $derived(review.undoable.some((i) => i.state === "approved"));
const discarded = $derived(review.undoable.some((i) => i.state === "rejected"));

let button = $state<HTMLButtonElement>();

const undo = () => undoDecision(review, button);

// Cmd+Z outside a text field does the same while Undo shows.
$effect(() =>
  review.undoable.length > 0
    ? offerUndo({ run: () => void undo(), busy: () => review.busy, where: () => button })
    : undefined,
);
</script>

{#if review.undoable.length > 0}
  <button
    type="button"
    class="btn sm quiet"
    data-testid="review-undo"
    aria-disabled={review.busy}
    title={kept ? `${keptWhere(review.branch)} Undo lasts until you commit.` : undefined}
    bind:this={button}
    onclick={() => void undo()}>Undo</button
  >
  {#if discarded}
    <button
      type="button"
      class="btn sm quiet"
      data-testid="review-start-again"
      onclick={() => void startAgainFrom(transport, workspace, review.session).catch((err) => announce(String(err)))}
      >Start again</button
    >
  {/if}
  {#if kept && commit}
    <button
      type="button"
      class="btn sm quiet"
      data-testid="review-commit"
      title="Opens your project's Git to commit the kept changes"
      onclick={() => workspace.setSide({ open: true, tab: "changes", scope: "project" })}>Commit…</button
    >
  {/if}
{/if}
