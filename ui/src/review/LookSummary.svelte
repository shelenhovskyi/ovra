<script lang="ts">
// The Summary tab of the Look window (owner, 2026-12-08): the work as a
// person sees it. The agent's first and last screenshots (browser, simulator,
// preview) side by side and big, before and after; then one column read like
// the agent's report (owner chose B, 2026-12-09): Done as short points, each
// led by its label; Checked as the agent's own result first, with the checks
// Ovra saw run folded into one line, each in words and its command under
// it; Left as points in an island. The diff is the Changes tab's. Pictures
// load when shown; a task without any shows its points alone.
import AgentText from "../agents/AgentText.svelte";
import { nothingLeft } from "../agents/summary";
import { shotCaption } from "../inbox/shots";
import Icon from "../shell/Icon.svelte";
import CheckOutput from "./CheckOutput.svelte";
import { donePoints, pointLead } from "./look-list";
import { type Shot, TaskShots } from "./look-shots.svelte";
import type { OpenReview } from "./open-review.svelte";
import type { CheckResult, CheckRow } from "./summary";

let { review }: { review: OpenReview } = $props();

const summary = $derived(review.summary);
const points = $derived(donePoints(summary.done, review.items.map((i) => i.summary).find((t) => t?.trim()) ?? null));
const left = $derived(summary.left !== null && !nothingLeft(summary.left) ? donePoints(summary.left, null, 6) : []);
const sessions = $derived([...new Set(review.items.map((i) => i.session))]);
/** The rows open by themselves only when one needs the person's eye. */
const unusual = $derived(summary.checks.filter((c) => c.result !== "passed"));
const ranLine = $derived.by(() => {
  const n = summary.checks.length;
  const count = n === 1 ? "1 check ran" : `${n} checks ran`;
  if (unusual.length === 0) return n === 1 ? `${count} and passed` : `${count}, all passed`;
  const failed = unusual.filter((c) => c.result === "failed").length;
  if (failed > 0) return `${count}, ${failed} failed`;
  return `${count}, ${unusual.length} not passed yet`;
});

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

/** A point with its lead made quiet: "**Dependencies:** freezed …". */
function led(point: string): string {
  const split = pointLead(point);
  return split ? `**${split.lead}:** ${split.rest}` : point;
}

/** What a row says: the agent's description, else what ran ("Ran flutter test"). */
function said(check: CheckRow): string {
  return check.about ?? (check.project ? `Project check · ${check.ran}` : `Ran ${check.ran}`);
}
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
  <div class="report">
    <section aria-labelledby="look-done">
      <h3 id="look-done">Done</h3>
      {#if points.length > 0}
        <ul class="points done">
          {#each points as point, i (i)}<li><AgentText text={led(point)} /></li>{/each}
        </ul>
      {:else}
        <p class="unsaid">The agent did not say what it did.</p>
      {/if}
    </section>
    <section aria-labelledby="look-checked" data-testid="look-checked">
      <h3 id="look-checked">Checked</h3>
      {#if summary.checked !== null}<div class="said"><AgentText text={summary.checked} /></div>{/if}
      {#if summary.checks.length > 0}
        <details class="ran" open={unusual.length > 0}>
          <summary
            ><Icon name={unusual.length === 0 ? "check" : GLYPH[unusual[0]?.result ?? "passed"]} small /><span
              >{ranLine}</span
            ></summary
          >
          <ul class="checks">
            {#each summary.checks as check (check.command)}
              <li data-result={check.result}>
                <Icon name={GLYPH[check.result]} small />
                <div class="what">
                  <span>{said(check)}{check.result === "passed" ? "" : ` · ${check.text}`}</span>
                  {#if check.output}<CheckOutput {review} output={check.output} />{/if}
                  <details class="cmd">
                    <summary>Command</summary>
                    <pre>{check.command}</pre>
                  </details>
                </div>
              </li>
            {/each}
          </ul>
        </details>
      {:else if summary.checked === null}
        <p class="unsaid">No checks ran.</p>
      {/if}
    </section>
    {#if left.length > 0}
      <section aria-labelledby="look-left" data-testid="look-left">
        <h3 id="look-left">Left</h3>
        <ul class="points island">
          {#each left as point, i (i)}<li><AgentText text={led(point)} /></li>{/each}
        </ul>
      </section>
    {/if}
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
  .report {
    display: flex;
    flex-direction: column;
    gap: var(--sp-6);
    width: 100%;
    max-width: 640px;
    margin: 0 auto;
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
  .points li {
    position: relative;
    padding-left: var(--sp-4);
    font: var(--t-body);
  }
  .points li::before {
    position: absolute;
    top: 0.6em;
    left: 2px;
    width: 6px;
    height: 6px;
    background: var(--text-2);
    border-radius: 50%;
    content: "";
  }
  .done li::before {
    background: var(--accent);
  }
  .points :global(p) {
    margin: 0;
  }
  /* A point's lead reads quieter than what it says. */
  .points :global(p > strong:first-child) {
    color: var(--text-2);
    font-weight: 400;
  }
  .island {
    padding: var(--sp-3) var(--sp-4);
    background: var(--s2);
    border-radius: var(--r-lg);
    box-shadow: var(--island-ring);
  }
  .said {
    margin-bottom: var(--sp-2);
  }
  .said :global(p) {
    margin: 0;
  }
  .ran > summary {
    display: flex;
    gap: var(--sp-2);
    align-items: center;
    padding: var(--sp-1) var(--sp-2);
    margin-left: calc(-1 * var(--sp-2));
    color: var(--text-2);
    font: var(--t-small);
    list-style: none;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  .ran > summary::-webkit-details-marker,
  .cmd > summary::-webkit-details-marker {
    display: none;
  }
  .ran > summary:hover {
    background: var(--hover);
  }
  .ran > summary > :global(svg) {
    color: var(--accent);
  }
  .checks {
    gap: var(--sp-1);
    margin-top: var(--sp-1);
  }
  .checks li {
    display: flex;
    gap: var(--sp-2);
    align-items: baseline;
    font: var(--t-small);
  }
  .checks li > :global(svg) {
    flex: none;
    align-self: flex-start;
    margin-top: 2px;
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
  .what {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .cmd > summary {
    width: fit-content;
    color: var(--text-2);
    font: var(--t-caption);
    list-style: none;
    cursor: pointer;
  }
  .cmd pre {
    max-height: 160px;
    margin: var(--sp-1) 0 0;
    padding: var(--sp-2) var(--sp-3);
    overflow: auto;
    color: var(--text-2);
    font: 0.75rem / 1.125rem var(--mono);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    background: var(--s2);
    border-radius: var(--r-sm);
  }
  .unsaid {
    margin: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  @media (forced-colors: active) {
    .points li::before {
      background: CanvasText;
    }
  }
</style>
