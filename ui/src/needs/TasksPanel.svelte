<script lang="ts">
// The tasks under the Needs you button while the side lies over the whole
// window (owner, 2026-12-06, variant D): the list and the conversation are
// covered then, and this is the one way to them without leaving the code.
// First the task list; a row opens that task's conversation here (the
// window's selection follows, so stepping back from the side lands on it);
// Back returns to the list. It opens only on the person's press and closes
// with Esc, a press outside or the button again; it covers the top left
// corner, never half the window. While it is open the list and the page are
// drawn here only, not under the side as well (tasks-panel.svelte.ts).
import TaskCentre from "../centre/TaskCentre.svelte";
import Page from "../coordinator/Page.svelte";
import List from "../list/List.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";

let { onclose }: { onclose: () => void } = $props();

const { workspace } = useOvra();

/** The list first; a row chosen shows what it opened. */
let level = $state<"list" | "task">("list");

function picked(event: MouseEvent): void {
  if ((event.target as Element).closest("[data-row]")) level = "task";
}
</script>

<div class="panel" class:task={level === "task"} data-testid="tasks-panel">
  <div class="head">
    {#if level === "task"}
      <button type="button" class="btn quiet sm" data-testid="tasks-panel-back" onclick={() => (level = "list")}
        ><Icon name="chevron-left" small /><span>Tasks</span></button
      >
    {:else}
      <h2>Tasks</h2>
    {/if}
    <button type="button" class="btn quiet sm icon" aria-label="Close" title="Close (Esc)" onclick={onclose}
      ><Icon name="close" small /></button
    >
  </div>
  <div class="body">
    {#if level === "list"}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="list" onclick={picked}><List /></div>
    {:else if workspace.selected === "coordinator"}
      <div class="talk"><Page /></div>
    {:else}
      {#key workspace.selected}<div class="talk"><TaskCentre session={workspace.selected} /></div>{/key}
    {/if}
  </div>
</div>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    width: min(calc(var(--sp-12) * 8), calc(100vw - 2 * var(--sp-4)));
    height: min(calc(var(--sp-12) * 10), calc(100vh - var(--sp-12) * 2));
    margin: calc(-1 * var(--sp-2));
  }
  .panel.task {
    width: min(calc(var(--sp-12) * 11), calc(100vw - 2 * var(--sp-4)));
    height: min(calc(var(--sp-12) * 15), calc(100vh - var(--sp-12) * 2));
  }
  .head {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-2);
    padding: var(--sp-2) var(--sp-2) var(--sp-2) var(--sp-4);
    border-bottom: 1px solid var(--separator);
  }
  .panel.task .head {
    padding-inline-start: var(--sp-2);
  }
  h2 {
    margin: 0;
    font: var(--t-headline);
  }
  .body {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }
  .list,
  .talk {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    overflow: hidden;
  }
  /* The side already lies over the window: its toggle in the task's header would only fold it away under the panel. */
  .talk :global([data-testid="centre-side"]) {
    display: none;
  }
</style>
