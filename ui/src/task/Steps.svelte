<script lang="ts">
// The task's plan as its lead set it (`set_steps`, ADR 0028): one line per step
// with the glyph of the task list, a check when done, the turning ring for the step
// being worked on (still while the task does not work) and a dashed ring for what
// comes next. It stays at the top of the conversation as it scrolls.
import StatusGlyph from "../kit/StatusGlyph.svelte";
import type { Step } from "../lib/protocol";

let { steps, working }: { steps: readonly Step[]; working: boolean } = $props();
</script>

<ol class="steps" aria-label="Steps" data-testid="task-steps">
  {#each steps as step, at (at)}
    <li data-state={step.state}>
      <StatusGlyph kind={step.state === "done" ? "done" : "working"} still={step.state === "next" || (step.state === "now" && !working)} />
      <span class="text">{step.text}<span class="visually-hidden">, {step.state}</span></span>
    </li>
  {/each}
</ol>

<style>
  .steps {
    position: sticky;
    top: 0;
    z-index: 1;
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin: 0 0 var(--sp-3);
    padding: var(--sp-2) 0;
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
