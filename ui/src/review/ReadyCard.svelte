<script lang="ts">
// "Ready to look at" at the end of a task's conversation (owner, 2026-12-08):
// where the Keep bar stood over the reply box, the finished work now waits as
// a card, last like a message: the before and after pictures small, what came
// of it in one line, and Look, which opens the Look window on it. The reply
// box stays free under it.
import { reviewInbox } from "../inbox/reviews.svelte";
import type { SessionId } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { donePoints } from "./look-list";
import { lookQueue } from "./look-queue.svelte";
import { TaskShots } from "./look-shots.svelte";
import type { OpenReview } from "./open-review.svelte";

let { review, session }: { review: OpenReview; session: SessionId } = $props();

const { transport } = useOvra();
const inbox = reviewInbox(transport);
const queue = lookQueue(transport);

const sessions = $derived([...new Set(review.items.map((i) => i.session))]);
// svelte-ignore state_referenced_locally
const shots = new TaskShots(inbox, () => sessions);
$effect(() => shots.watch());
const thumbs = $derived([shots.pair.before, shots.pair.after].filter((s) => s !== null));

/** "3 things done · 2 checks pass · 4 files": what the Summary holds, counted. */
const line = $derived.by(() => {
  const summary = review.summary;
  const points = donePoints(summary.done, review.items.map((i) => i.summary).find((t) => t?.trim()) ?? null).length;
  const passed = summary.checks.filter((c) => c.result === "passed").length;
  const failed = summary.checks.filter((c) => c.result === "failed").length;
  const files = review.list.files.length;
  return [
    points > 1 ? `${points} things done` : "",
    failed > 0 ? `${failed === 1 ? "1 check fails" : `${failed} checks fail`}` : "",
    failed === 0 && passed > 0 ? `${passed === 1 ? "1 check passes" : `${passed} checks pass`}` : "",
    files > 0 ? `${files === 1 ? "1 file" : `${files} files`}` : "",
  ]
    .filter((w) => w)
    .join(" · ");
});
</script>

<div class="ready" data-testid="ready-card">
  {#if thumbs.length > 0}
    <span class="thumbs" aria-hidden="true">
      {#each thumbs as shot (`${shot.session}:${shot.id}`)}
        {@const src = shots.src(shot)}
        {#if src && src !== "failed"}<img {src} alt="" />{:else}<span class="blank"></span>{/if}
      {/each}
    </span>
  {/if}
  <span class="text">
    <span class="head">Ready to look at</span>
    {#if line}<span class="line">{line}</span>{/if}
  </span>
  <!-- Next (Alt+J) to this work lands on Look, as it did on Keep (needs/queue.ts keys). -->
  <button
    type="button"
    class="btn primary sm"
    data-testid="ready-look"
    data-need={review.items[0] ? `review:${review.items[0].id}` : undefined}
    onclick={() => queue.look(session)}>Look</button
  >
</div>

<style>
  .ready {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    margin-block: var(--sp-3);
    padding: var(--sp-2) var(--sp-3) var(--sp-2) var(--sp-2);
    background: var(--s1);
    border: 1px solid var(--separator);
    border-radius: var(--r-lg);
  }
  .thumbs {
    display: flex;
    flex: none;
    gap: var(--sp-1);
  }
  img,
  .blank {
    display: block;
    width: 40px;
    height: 52px;
    object-fit: cover;
    object-position: top;
    background: var(--s2);
    border: 1px solid var(--separator);
    border-radius: var(--r-xs);
  }
  .text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    padding-inline-start: var(--sp-1);
  }
  .head {
    font: var(--t-headline);
  }
  .line {
    overflow: hidden;
    color: var(--text-2);
    font: var(--t-small);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
</style>
