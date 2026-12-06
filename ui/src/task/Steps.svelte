<script lang="ts">
// The task's plan as its lead set it (`set_steps`, ADR 0028): one line per step
// with the glyph of the task list, a check when done, the turning ring for the step
// being worked on (still while the task does not work) and a dashed ring for what
// comes next. It stays above the conversation, which scrolls on its own.
// A plan of more than one step folds to one line, the step at hand and how many
// are done; a press on that line opens the whole list.
import StatusGlyph from "../kit/StatusGlyph.svelte";
import type { Step } from "../lib/protocol";

let {
  steps,
  working,
  over = false,
}: {
  steps: readonly Step[];
  working: boolean;
  /** The task's work was kept or discarded: every step reads as done, though its lead never said so. */
  over?: boolean;
} = $props();

const id = $props.id();
let open = $state(false);
const shown = $derived(steps.map((step) => ({ text: step.text, state: over ? ("done" as const) : step.state })));
const done = $derived(shown.filter((step) => step.state === "done").length);
/** The step being worked on, else the next one, else the last (all done). */
const atHand = $derived(
  shown.find((step) => step.state === "now") ?? shown.find((step) => step.state === "next") ?? shown[shown.length - 1],
);
const folds = $derived(shown.length > 1);
</script>

{#snippet glyph(state: Step["state"])}
  <StatusGlyph kind={state === "done" ? "done" : "working"} still={state === "next" || (state === "now" && !working)} />
{/snippet}

<div class="steps" data-testid="task-steps">
  {#if folds}
    <button
      type="button"
      class="fold disclose"
      aria-expanded={open}
      aria-controls={`${id}-list`}
      data-testid="task-steps-fold"
      onclick={() => (open = !open)}
    >
      {#if open}
        <span class="text">Steps</span>
      {:else if done === shown.length}
        {@render glyph("done")}
        <span class="text">All {shown.length} steps done</span>
      {:else if atHand}
        {@render glyph(atHand.state)}
        <span class="text">{atHand.text}<span class="visually-hidden">, {atHand.state}</span></span>
      {/if}
      {#if done < shown.length}
        <span class="count" aria-hidden="true">{done} of {shown.length}</span>
        <span class="visually-hidden">{`, ${done} of ${shown.length} done`}</span>
      {/if}
    </button>
  {/if}
  {#if open || !folds}
    <ol id={`${id}-list`} aria-label="Steps">
      {#each shown as step, at (at)}
        <li data-state={step.state}>
          {@render glyph(step.state)}
          <span class="text">{step.text}<span class="visually-hidden">, {step.state}</span></span>
        </li>
      {/each}
    </ol>
  {/if}
</div>

<style>
  /* On the text's line (Centre's --centre-inset), above the conversation's own scroll. */
  .steps {
    flex: none;
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    padding: var(--sp-2) var(--centre-inset, 0);
    font: var(--t-small);
    color: var(--text-2);
    background: var(--s1);
  }
  ol {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li,
  .fold {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
  }
  .fold {
    width: 100%;
    margin: 0;
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    color: var(--text);
    text-align: start;
    cursor: pointer;
  }
  .fold::before {
    margin-right: 0;
  }
  /* The list sits under the fold's words, past its chevron. */
  .fold + ol {
    padding-inline-start: calc(var(--sp-3) + var(--sp-2));
  }
  li[data-state="now"] {
    color: var(--text);
  }
  .text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .count {
    flex: none;
    margin-inline-start: auto;
    color: var(--text-2);
    font-variant-numeric: tabular-nums;
  }
</style>
