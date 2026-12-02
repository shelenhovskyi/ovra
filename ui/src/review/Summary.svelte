<script lang="ts">
// The first item of a task's review (docs/specs/redesign-board.md, R2):
// What was done, Checked (real commands with their results), Left for you,
// then what to look at closely and the agent's screenshots. Everything the
// agent wrote is plain text here. The git warning stays on top: Keep and
// Discard never touch git's own settings, so the person checks them.

import AgentShots from "../inbox/AgentShots.svelte";
import BehindNotice from "../inbox/BehindNotice.svelte";
import { gitWarning } from "../inbox/describe";
import ExplainCard from "../inbox/ExplainCard.svelte";
import LookCloser from "../inbox/LookCloser.svelte";
import PrPanel from "../inbox/PrPanel.svelte";
import SecondOpinion from "../inbox/SecondOpinion.svelte";
import Icon from "../shell/Icon.svelte";
import { fileKey } from "./model";
import type { OpenReview } from "./open-review.svelte";
import type { CheckResult } from "./summary";

let { review, task = "this task" }: { review: OpenReview; task?: string } = $props();

const summary = $derived(review.summary);
// The project moved on: a banner on top (concept B), its button in the decision bar when files clash.
const behind = $derived(
  // A part of a split task merges by itself: it says so only once its Keep met a real conflict.
  review.items.filter(
    (i) => review.open.includes(i) && ((i.behind && !i.behind.merges) || review.inbox.updated?.id === i.id),
  ),
);
const warnings = $derived(review.items.map(gitWarning).filter((w): w is string => w !== null));
const GLYPH: Record<CheckResult, "check" | "error" | "clock" | "minus"> = {
  passed: "check",
  failed: "error",
  running: "clock",
  not_run: "minus",
};
</script>

<div class="summary" data-testid="review-summary">
  {#each behind as item (item.id)}
    <div class="moved" role="note">
      <h3><Icon name="warning" small />Your project changed</h3>
      <BehindNotice
        inbox={review.inbox}
        {item}
        inBar
        onsaid={(said) => (review.said = said)}
        onask={(text) => (review.toAsk = text)}
      />
    </div>
  {/each}
  {#each warnings as warning (warning)}
    <p class="git" role="note"><Icon name="warning" small />{warning}</p>
  {/each}
  <section aria-labelledby="review-done">
    <h3 id="review-done"><Icon name="check" small />What was done</h3>
    <p class:unsaid={summary.done === null}>{summary.done ?? "The agent did not say."}</p>
  </section>
  <section aria-labelledby="review-checked">
    <h3 id="review-checked"><Icon name="shield-check" small />Checked</h3>
    {#if summary.checks.length > 0}
      <ul class="checks">
        {#each summary.checks as check (check.command)}
          <li data-result={check.result}>
            <Icon name={GLYPH[check.result]} small />
            <code title={check.command}>{check.command}</code>
            <span class="result">{check.text}</span>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="unsaid">No test or check command ran.</p>
    {/if}
    {#if summary.checked}<p class="said">The agent says: {summary.checked}</p>{/if}
  </section>
  {#if summary.left !== null}
    <section aria-labelledby="review-left">
      <h3 id="review-left"><Icon name="person" small />Left for you</h3>
      <p>{summary.left}</p>
    </section>
  {/if}
  {#each review.items as item (item.id)}
    {#if item.pull_request}<PrPanel inbox={review.inbox} {item} pr={item.pull_request} onsaid={(said) => (review.said = said)} />{/if}
    {#if review.readers?.explain.state(item.id)}
      <ExplainCard explainer={review.readers.explain} {item} {task} onselect={(path) => review.show(fileKey(item.project, path))} />
    {/if}
    {#if review.readers?.opinion.state(item.id)}
      <SecondOpinion
        reading={review.readers.opinion}
        {item}
        {task}
        author={null}
        startable={[]}
        onselect={(path) => review.show(fileKey(item.project, path))}
        onask={(text) => (review.toAsk = text)}
      />
    {/if}
    <LookCloser inbox={review.inbox} {item} onopen={(path) => review.show(fileKey(item.project, path))} />
  {/each}
  {#if review.items[0]}<AgentShots inbox={review.inbox} item={review.items[0]} />{/if}
</div>

<style>
  .summary {
    display: flex;
    flex-direction: column;
    gap: var(--gap-ctl);
    padding: var(--pad-panel);
  }
  section,
  .moved,
  .git {
    padding: var(--pad-panel);
    background: var(--s1);
    border-radius: var(--r-md);
  }
  h3 {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    margin: 0 0 var(--sp-2);
    font: var(--t-headline);
  }
  p {
    margin: 0;
    font: var(--t-body);
    overflow-wrap: anywhere;
  }
  .unsaid,
  .said {
    color: var(--text-2);
  }
  .said {
    margin-top: var(--sp-2);
    font: var(--t-small);
  }
  .git {
    display: flex;
    gap: var(--sp-2);
    font: var(--t-small);
    color: var(--text);
    background: var(--warn-soft);
  }
  .checks {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .moved {
    background: var(--warn-soft);
  }
  .checks li {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: baseline;
    gap: var(--sp-2);
  }
  /* A long command stays on one line, the whole of it in its tooltip. */
  code {
    overflow: hidden;
    font-family: var(--mono);
    font-size: var(--fs-ui-sm);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .result {
    color: var(--text-2);
    font: var(--t-small);
    font-variant-numeric: tabular-nums;
  }
  [data-result="failed"] .result {
    color: var(--danger);
  }
</style>
