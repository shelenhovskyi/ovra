<script lang="ts">
// All changes | Last step, above a task's changed files: after the person
// asked for changes, the last step shows only what the agent's latest turn
// changed (`docs/specs/checkpoints.md`, "The last step"). Shown only for
// items with an earlier turn; Keep and Discard still act on every change.
import type { ReviewInbox } from "./reviews.svelte";

let { inbox }: { inbox: ReviewInbox } = $props();
</script>

<div class="scope" role="group" aria-label="Changes to show" data-testid="step-scope">
  {#each [{ label: "All changes", last: false }, { label: "Last step", last: true }] as scope (scope.label)}
    <button
      type="button"
      aria-pressed={inbox.lastStepOnly === scope.last}
      title={scope.last ? "Only what the agent changed since your last message" : "Everything the task changed"}
      onclick={() => {
        if (inbox.lastStepOnly !== scope.last) inbox.setLastStepOnly(scope.last);
      }}>{scope.label}</button
    >
  {/each}
</div>

<style>
  .scope {
    display: inline-flex;
    padding: 2px;
    gap: 2px;
    background: var(--s2);
    border-radius: var(--r-pill);
  }
  button {
    height: calc(var(--ctl-sm) - 6px);
    padding: 0 var(--sp-3);
    font: 500 12px var(--font);
    color: var(--text-2);
    background: none;
    border: 0;
    border-radius: var(--r-pill);
    cursor: default;
  }
  button:hover {
    color: var(--text);
  }
  /* The bolder label says which is on; forced colours get a system outline. */
  button[aria-pressed="true"] {
    color: var(--text);
    font-weight: 600;
    background: var(--s1);
    box-shadow: 0 0 0 1px var(--separator);
  }
  @media (forced-colors: active) {
    button[aria-pressed="true"] {
      outline: 1px solid Highlight;
    }
  }
</style>
