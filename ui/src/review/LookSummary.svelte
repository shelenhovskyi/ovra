<script lang="ts">
// The Summary tab of the Look window (owner, 2026-12-08): the work as a
// person sees it. The agent's first and last screenshots (browser, simulator,
// preview) side by side and big, before and after; then Done, what the agent
// did in two to four points, and Checked, the checks Ovra saw run with their
// results. The diff is the Changes tab's. Pictures load when shown; a task
// without any shows its points alone.
import AgentText from "../agents/AgentText.svelte";
import { nothingLeft } from "../agents/summary";
import { shotCaption } from "../inbox/shots";
import Icon from "../shell/Icon.svelte";
import { donePoints } from "./look-list";
import { type Shot, TaskShots } from "./look-shots.svelte";
import type { OpenReview } from "./open-review.svelte";
import type { CheckResult } from "./summary";

let { review }: { review: OpenReview } = $props();

const summary = $derived(review.summary);
const points = $derived(donePoints(summary.done, review.items.map((i) => i.summary).find((t) => t?.trim()) ?? null));
const sessions = $derived([...new Set(review.items.map((i) => i.session))]);

// svelte-ignore state_referenced_locally
const shots = new TaskShots(review.inbox, () => sessions);
$effect(() => shots.watch());
const pair = $derived(shots.pair);

const GLYPH: Record<CheckResult, "check" | "error" | "clock" | "minus" | "warning"> = {
  passed: "check",
  failed: "error",
  running: "clock",
  not_run: "minus",
  asks: "warning",
};
</script>

{#snippet picture(shot: Shot, word: string)}
  {@const src = shots.src(shot)}
  <figure>
    {#if src && src !== "failed"}<img {src} alt="{word}: {shotCaption(shot)}" />{:else}<span class="blank"
        >{src === "failed" ? "No longer kept" : ""}</span
      >{/if}
    <figcaption>{word} · {shotCaption(shot)}</figcaption>
  </figure>
{/snippet}

<div class="look-summary" data-testid="look-summary">
  {#if pair.after}
    <div class="shots" data-testid="look-shots">
      {#if pair.before}{@render picture(pair.before, "Before")}<span class="arrow" aria-hidden="true"
          ><Icon name="chevron-right" small /></span
        >{/if}
      {@render picture(pair.after, pair.before ? "After" : "Screenshot")}
    </div>
  {/if}
  <div class="cols">
    <section aria-labelledby="look-done">
      <h3 id="look-done">Done</h3>
      {#if points.length > 0}
        <ul class="done">
          {#each points as point, i (i)}<li><AgentText text={point} /></li>{/each}
        </ul>
      {:else}
        <p class="unsaid">The agent did not say what it did.</p>
      {/if}
      {#if summary.left !== null && !nothingLeft(summary.left)}
        <div class="left"><AgentText text="**Left:** {summary.left}" /></div>
      {/if}
    </section>
    <section aria-labelledby="look-checked">
      <h3 id="look-checked">Checked</h3>
      {#if summary.checks.length > 0}
        <ul class="checks">
          {#each summary.checks as check (check.command)}
            <li data-result={check.result}>
              <Icon name={GLYPH[check.result]} small /><span title={check.command}
                >{check.about ?? check.command}{check.result === "passed" ? "" : ` · ${check.text}`}</span
              >
            </li>
          {/each}
        </ul>
      {:else if summary.checked !== null}
        <AgentText text={summary.checked} />
      {:else}
        <p class="unsaid">No checks ran.</p>
      {/if}
    </section>
  </div>
</div>

<style>
  .look-summary {
    display: flex;
    flex-direction: column;
    gap: var(--sp-5);
    padding: var(--sp-5) var(--sp-6);
  }
  .shots {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--sp-4);
    min-height: 0;
  }
  figure {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
    max-width: 46%;
    margin: 0;
  }
  img,
  .blank {
    display: block;
    max-width: 100%;
    max-height: min(42vh, 380px);
    object-fit: contain;
    border: 1px solid var(--separator);
    border-radius: var(--r-md);
    background: var(--s1);
  }
  .blank {
    display: grid;
    place-items: center;
    width: 200px;
    height: 160px;
    color: var(--text-2);
    font: var(--t-small);
  }
  figcaption {
    max-width: 100%;
    overflow: hidden;
    color: var(--text-2);
    font: var(--t-caption);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .arrow {
    flex: none;
    color: var(--text-2);
  }
  .cols {
    display: grid;
    grid-template-columns: 3fr 2fr;
    gap: var(--sp-6);
  }
  h3 {
    margin: 0 0 var(--sp-2);
    color: var(--text-2);
    font: var(--t-caption);
  }
  ul {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .done li {
    position: relative;
    padding-left: var(--sp-4);
    font: var(--t-body);
  }
  .done li::before {
    position: absolute;
    top: 0.6em;
    left: 2px;
    width: 6px;
    height: 6px;
    background: var(--accent);
    border-radius: 50%;
    content: "";
  }
  .done :global(p) {
    margin: 0;
  }
  .checks li {
    display: flex;
    gap: var(--sp-2);
    align-items: baseline;
    font: var(--t-small);
  }
  .checks li > :global(svg) {
    align-self: center;
    color: var(--accent);
  }
  .checks [data-result="failed"] > :global(svg) {
    color: var(--danger);
  }
  .checks [data-result="running"] > :global(svg),
  .checks [data-result="not_run"] > :global(svg),
  .checks [data-result="asks"] > :global(svg) {
    color: var(--text-2);
  }
  .unsaid {
    margin: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  .left {
    margin: var(--sp-3) 0 0;
    font: var(--t-small);
  }
  @media (forced-colors: active) {
    .done li::before {
      background: CanvasText;
    }
  }
</style>
