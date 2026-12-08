<script lang="ts">
// The task's plan as its lead set it (`set_steps`, ADR 0028): one line per step
// with the glyph of the task list, a check when done, the turning ring for the step
// being worked on (a still dashed ring while the task does not work), its row lifted,
// and an empty circle for what comes next. It stays above the conversation, which scrolls on its own.
// A plan of more than one step folds to one line, the step at hand and how many
// are done; a press on that line opens the whole list. While the task works on a
// step, the task's header says it instead (TaskState) and opens the list from there
// (`line` false): one line and one turning ring, not two; opened, the ring turns on
// the list's row and the header's line stands still.
import StatusGlyph from "../kit/StatusGlyph.svelte";
import type { Step } from "../lib/protocol";

let {
  steps,
  working,
  over = false,
  line = true,
  open = $bindable(false),
  listId,
}: {
  steps: readonly Step[];
  working: boolean;
  /** The task's work was kept or discarded: every step reads as done, though its lead never said so. */
  over?: boolean;
  /** Shows the folded plan's own line; without it the list shows only while `open`. */
  line?: boolean;
  open?: boolean;
  listId?: string;
} = $props();

const ownId = $props.id();
const id = $derived(listId ?? `${ownId}-list`);
const shown = $derived(steps.map((step) => ({ text: step.text, state: over ? ("done" as const) : step.state })));
const done = $derived(shown.filter((step) => step.state === "done").length);
/** The step being worked on, else the next one, else the last (all done). */
const atHand = $derived(
  shown.find((step) => step.state === "now") ?? shown.find((step) => step.state === "next") ?? shown[shown.length - 1],
);
const folds = $derived(shown.length > 1);
const listed = $derived(folds ? open : line);
</script>

{#snippet glyph(state: Step["state"])}
  {#if state === "next"}
    <span class="todo" aria-hidden="true"></span>
  {:else}
    <StatusGlyph kind={state === "done" ? "done" : "working"} still={state === "now" && !working} />
  {/if}
{/snippet}

{#if (folds && line) || listed}
<div class="steps" class:opened={listed && folds && !line} data-testid="task-steps">
  {#if folds && line}
    <button
      type="button"
      class="fold disclose"
      aria-expanded={open}
      aria-controls={id}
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
  {#if listed}
    <ol {id} aria-label="Steps">
      {#each shown as step, at (at)}
        <li data-state={step.state}>
          {@render glyph(step.state)}
          <span class="text">{step.text}<span class="visually-hidden">, {step.state}</span></span>
        </li>
      {/each}
    </ol>
  {/if}
</div>
{/if}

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
  /* Opened from the task's header, the list is a surface of its own above the conversation
     (owner, 2026-12-08): its own ground, edge and shadow, as the Needs you list, so it reads
     as opened and nothing of the conversation shows through; z-index lifts the shadow over it. */
  .opened {
    position: relative;
    z-index: 1;
    padding-bottom: var(--sp-3);
  }
  .opened ol {
    padding: var(--sp-2) var(--sp-3);
    border: 1px solid var(--separator);
    border-radius: var(--r-md);
    background: var(--s2);
    box-shadow: var(--card-shadow);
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
  /* The step at hand: its row lifted, so the eye finds it among the rest. */
  li[data-state="now"] {
    margin-inline: calc(-1 * var(--sp-2));
    padding: 2px var(--sp-2);
    border-radius: var(--r-sm);
    background: var(--s3);
    color: var(--text);
  }
  /* Not begun: an empty circle, plainly not the dashed ring of a step that waits to go on. */
  .todo {
    flex: none;
    width: 14px;
    height: 14px;
    border: 1.5px solid var(--text-3);
    border-radius: 50%;
    box-sizing: border-box;
    opacity: 0.6;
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
