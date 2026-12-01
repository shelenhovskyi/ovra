<script lang="ts">
// The task sheet's right rail (docs/specs/redesign-board.md, T5): the task's
// parts, then the steps of the agent's to-do list with the current one
// marked. The sheet shows it at 1440 or with the board hidden; below that
// the header's PartsButton opens the same parts.
import Icon from "../shell/Icon.svelte";
import Parts from "./Parts.svelte";
import type { PartRow, Step } from "./rail";

let {
  parts,
  steps,
  current,
  onpart,
}: {
  parts: PartRow[];
  steps: Step[];
  current: string | undefined;
  onpart: (part: string | undefined) => void;
} = $props();
</script>

<aside class="rail" aria-label="Progress" data-testid="task-rail">
  {#if parts.length > 0}
    <section aria-labelledby="task-rail-parts">
      <h3 id="task-rail-parts">Parts</h3>
      <Parts {parts} {current} {onpart} />
    </section>
  {/if}
  {#if steps.length > 0}
    <section aria-labelledby="task-rail-steps">
      <h3 id="task-rail-steps">Steps</h3>
      <ol class="steps">
        {#each steps as step, i (i)}
          <li class={step.state}>
            <Icon name={step.state === "done" ? "check" : step.state === "current" ? "chevron-right" : "dot"} small />
            <span
              >{step.text}{#if step.state === "current"}<span class="visually-hidden">{" (current step)"}</span
              >{:else if step.state === "done"}<span class="visually-hidden">{" (done)"}</span>{/if}</span
            >
          </li>
        {/each}
      </ol>
    </section>
  {/if}
</aside>

<style>
  .rail {
    display: flex;
    flex-direction: column;
    gap: var(--gap-group);
    min-height: 0;
    overflow-y: auto;
  }
  h3 {
    margin: 0 0 var(--sp-2);
    padding-inline: var(--sp-2);
    font: var(--t-small);
    font-weight: 600;
    color: var(--text-2);
  }
  .steps {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    margin: 0;
    padding: 0 var(--sp-2);
    list-style: none;
    font: var(--t-small);
  }
  .steps li {
    display: flex;
    align-items: flex-start;
    gap: var(--sp-2);
    color: var(--text-2);
  }
  .steps li.current {
    color: var(--text);
    font-weight: 600;
  }
  /* Done steps keep readable text (4.5:1); the check mark tells them apart. */
  .steps li.done {
    color: var(--text-2);
  }
</style>
