<script lang="ts">
// The first item of a task's review (docs/specs/redesign-board.md, R2): what
// was done, the checks Ovra saw run with their results, what is left for the
// person, then what to look at closely and the agent's screenshots. One quiet
// block, no headings: a line shows only when it says something (no "Left"
// when nothing is, the agent's words on checks only when Ovra saw none).
// What the agent wrote is its Markdown, sanitized (`AgentText`); a file it
// names opens in this review. The git warning stays on top: Keep and Discard
// never touch git's own settings, so the person checks them.

import AgentText from "../agents/AgentText.svelte";
import { nothingLeft } from "../agents/summary";
import AgentRecordings from "../inbox/AgentRecordings.svelte";
import AgentShots from "../inbox/AgentShots.svelte";
import BehindNotice from "../inbox/BehindNotice.svelte";
import { gitWarning } from "../inbox/describe";
import ExplainCard from "../inbox/ExplainCard.svelte";
import LookCloser from "../inbox/LookCloser.svelte";
import PrPanel from "../inbox/PrPanel.svelte";
import SecondOpinion from "../inbox/SecondOpinion.svelte";
import Icon from "../shell/Icon.svelte";
import CheckOutput from "./CheckOutput.svelte";
import { fileKey } from "./model";
import type { OpenReview } from "./open-review.svelte";
import type { CheckResult } from "./summary";

let {
  review,
  task = "this task",
  flat = false,
}: {
  review: OpenReview;
  task?: string;
  /** In a stream (a narrow side) what the agent did is plain text on the side's sheet, not a card in it. */
  flat?: boolean;
} = $props();

const summary = $derived(review.summary);
// The project moved on: a banner on top (concept B), its button in the decision bar when files clash.
const behind = $derived(
  // A part of a split task merges by itself: it says so only once its Keep met a real conflict.
  review.items.filter(
    (i) => review.open.includes(i) && ((i.behind && !i.behind.merges) || review.inbox.updated?.id === i.id),
  ),
);
/** A file the agent named (`src/a.ts:12`) shows in this review when it is one of the changed files. */
function openNamed(href: string): void {
  const path = href.replace(/:\d+$/, "");
  const file = review.list.files.find((f) => f.file.path === path || f.file.path.endsWith(`/${path}`));
  if (file) review.show(file.key);
}
const warnings = $derived(review.items.map(gitWarning).filter((w): w is string => w !== null));
const GLYPH: Record<CheckResult, "check" | "error" | "clock" | "minus" | "warning"> = {
  passed: "check",
  failed: "error",
  running: "clock",
  not_run: "minus",
  asks: "warning",
};
</script>

<div class="summary" class:flat data-testid="review-summary">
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
  <section class="said" aria-label="What the agent did">
    {#if summary.done === null}
      <p class="unsaid">The agent did not say what it did.</p>
    {:else}
      <AgentText text={summary.done} onlink={openNamed} />
    {/if}
    {#if summary.checks.length > 0}
      <ul class="checks" aria-label="Checks">
        {#each summary.checks as check (check.command)}
          {#if check.item !== undefined}
            {@const item = check.item}
            <li class="asks" data-result="asks" data-testid="check-asks">
              <Icon name="warning" small />
              <span>The check runs on this computer as you, with no sandbox: <code class="whole">{check.command}</code></span>
              <button type="button" class="btn sm" onclick={() => void review.inbox.runCheck(item, check.command)}>Run it</button>
            </li>
          {:else}
          <li data-result={check.result}>
            <Icon name={GLYPH[check.result]} small />
            {#if check.about}
              <span class="about" title={check.command}>{check.about}</span>
            {:else}
              <code title={check.command}>{check.command}</code>
            {/if}
            <span class="result">{check.text}</span>
            {#if check.output}<div class="output"><CheckOutput {review} output={check.output} /></div>{/if}
          </li>
          {/if}
        {/each}
      </ul>
    {:else if summary.checked !== null}
      <div class="note"><AgentText text="The agent says: {summary.checked}" onlink={openNamed} /></div>
    {:else}
      <p class="unsaid note">No checks ran.</p>
    {/if}
    {#if summary.left !== null && !nothingLeft(summary.left)}
      <div class="left"><AgentText text="**Left:** {summary.left}" onlink={openNamed} /></div>
    {/if}
  </section>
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
        onselect={(path) => review.show(fileKey(item.project, path))}
        onask={(text) => (review.toAsk = text)}
      />
    {/if}
    <LookCloser inbox={review.inbox} {item} onopen={(path) => review.show(fileKey(item.project, path))} />
  {/each}
  {#if review.items[0]}
    <AgentShots inbox={review.inbox} item={review.items[0]} />
    <AgentRecordings inbox={review.inbox} item={review.items[0]} />
  {/if}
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
  .said {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  /* Flat: the text starts --pad-panel from the side's edge, like the part picker above it and the file under it. */
  .flat {
    padding: var(--sp-3) var(--pad-panel);
  }
  .flat .said {
    gap: var(--sp-1);
    padding: 0;
    background: none;
  }
  .said :global(.md) {
    margin-top: 0;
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
  .note {
    color: var(--text-2);
  }
  .note {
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
  /* The output reads under the row's words, as wide as they and the result. */
  .checks .output {
    grid-column: 2 / -1;
    min-width: 0;
  }
  /* A long command stays on one line, the whole of it in its tooltip. */
  code,
  .about {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  code {
    font-family: var(--mono);
    font-size: var(--fs-ui-sm);
  }
  /* What would run as the person shows whole. */
  .asks code.whole {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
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
