<script lang="ts">
// The task's state in its sheet's header: the glyph and word its card shows,
// and how long it waits or has worked (the repositories it changes are in
// More > Details). The minute count moves on by itself, on the same clock as the cards.
// While the footer acts on what waits (an approval, a question, the decision bar), the
// word is said there: the header keeps it for screen readers only, unless it waited an hour.
// While the task works on a step of its plan, the line names that step instead of "Working",
// with how many are done: one turning ring for the task, not one here and one over the plan.
// A plan of more than one step opens from it (`open`), the list above the conversation;
// opened, the ring and the step's words move to the list's row (owner, 2026-12-08: one
// turning ring at a time) and this line keeps the word, the time and how far the plan is.
import { untrack } from "svelte";
import { announce } from "../kit/announce.svelte";
import { clock, tickClock } from "../kit/clock.svelte";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD_GLYPH } from "../kit/status";
import { type HeaderInput, headerState } from "./header";

let {
  info,
  said = false,
  step = null,
  open = $bindable(false),
  controls,
}: {
  info: Omit<HeaderInput, "now">;
  said?: boolean;
  /** The plan's step being worked on, and how far the plan is; null without a plan. */
  step?: { text: string; done: number; total: number } | null;
  open?: boolean;
  /** The id of the plan's list this line opens. */
  controls?: string;
} = $props();

$effect(tickClock);
const shown = $derived(headerState({ ...info, now: clock.now }));
const glyph = $derived(WORD_GLYPH[shown.word]);
/** The word stays whole; how long it waits gives way in a narrow sheet. */
const word = $derived(shown.line.split(" · ")[0] ?? shown.line);
const time = $derived(shown.line.slice(word.length));
/** The step stands for the word only while the task works on it. */
const onStep = $derived(step !== null && (shown.word === "working" || shown.word === "background") ? step : null);
/**
 * The open task turning Ready for review or Failed is news the person waits
 * for: said once, as it happens (a toast steps aside for the open task).
 */
let was = untrack(() => shown.word);
$effect(() => {
  const now = shown.word;
  if (now === was) return;
  was = now;
  if (now === "ready-for-review" || now === "failed") untrack(() => announce(`${word}.`));
});
</script>

{#if onStep}
  <span class="state" data-testid="task-state" title={`${shown.line} · ${onStep.text}`}>
    {#if onStep.total > 1}
      <button
        type="button"
        class="word step disclose"
        data-word={shown.word}
        aria-expanded={open}
        aria-controls={controls}
        data-testid="task-steps-fold"
        onclick={() => (open = !open)}
        >{#if open}<span class="words"
            ><span class="text">{word}</span><span class="visually-hidden">: {onStep.text}</span><span class="time"
              >{time}</span
            ></span
          >{:else}<StatusGlyph kind={glyph.kind} progress={onStep} /><span class="words"
            ><span class="visually-hidden">{word}: </span><span class="text">{onStep.text}</span><span class="time"
              >{time}</span
            ></span
          >{/if}<span class="count" aria-hidden="true">{onStep.done} of {onStep.total}</span><span class="visually-hidden"
          >{`, ${onStep.done} of ${onStep.total} steps done`}</span
        ></button
      >
    {:else}
      <span class="word step" data-word={shown.word}
        ><StatusGlyph kind={glyph.kind} /><span class="words"
          ><span class="visually-hidden">{word}: </span><span class="text">{onStep.text}</span><span class="time"
            >{time}</span
          ></span
        ></span
      >
    {/if}
  </span>
{:else}
  <span class="state" class:visually-hidden={said && !time} data-testid="task-state" title={shown.line}>
    <span class="word" data-word={shown.word}
      ><StatusGlyph kind={glyph.kind} still={glyph.still} /><span class="words">{word}{#if time}<span class="time">{time}</span>{/if}</span></span
    >
  </span>
{/if}

<style>
  .state {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: var(--sp-3);
    font: var(--t-small);
    color: var(--text-2);
    white-space: nowrap;
  }
  .word {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-2);
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }
  .time {
    white-space: pre;
  }
  /* The step's line: its words give way (they are in the tooltip), the count and time stay. */
  .state:has(.step) {
    min-width: 0;
  }
  .step,
  .step .words {
    min-width: 0;
  }
  .step .words {
    display: flex;
    overflow: hidden;
  }
  .step .text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  button.step {
    margin: 0;
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    color: var(--text);
    text-align: start;
    cursor: pointer;
  }
  /* The chevron hangs before the line, so the ring stays under the title's first letter. */
  button.step::before {
    margin-inline-end: 0;
    /* The chevron is 12px, --sp-3. */
    margin-inline-start: calc(-1 * (var(--sp-3) + var(--sp-2)));
  }
  .count {
    flex: none;
    margin-inline-start: var(--sp-2);
    color: var(--text-2);
  }
  /* A narrower centre: how long it waits gives way to the title (it is in the tooltip). */
  @container centre (max-width: 900px) {
    .time {
      display: none;
    }
  }
  /* Warm only while the task waits for the person (P0-3 rule). */
  .word:is(
      [data-word="wants-approval"],
      [data-word="asks-you"],
      [data-word="check-failed"],
      [data-word="setup-failed"],
      [data-word="failed"]
    ) {
    color: var(--waits);
  }
  /* Ready is good news: the accent, as its glyph in the list. */
  .word[data-word="ready-for-review"] {
    color: var(--accent);
  }
</style>
