<script lang="ts">
// The task's plan as its lead set it (`set_steps`, ADR 0028): one line per step
// with the glyph of the task list, a check when done, the turning ring for the step
// being worked on (still while the task does not work) and a dashed ring for what
// comes next. It stays above the conversation, which scrolls on its own.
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
</script>

<ol class="steps" aria-label="Steps" data-testid="task-steps">
  {#each steps as step, at (at)}
    {@const state = over ? "done" : step.state}
    <li data-state={state}>
      <StatusGlyph kind={state === "done" ? "done" : "working"} still={state === "next" || (state === "now" && !working)} />
      <span class="text">{step.text}<span class="visually-hidden">, {state}</span></span>
    </li>
  {/each}
</ol>

<style>
  /* On the text's line (Centre's --centre-inset), above the conversation's own scroll. */
  .steps {
    flex: none;
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin: 0;
    padding: var(--sp-2) var(--centre-inset, 0);
    list-style: none;
    font: var(--t-small);
    color: var(--text-2);
    background: var(--s1);
  }
  li {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
  }
  li[data-state="now"] {
    color: var(--text);
  }
  .text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
