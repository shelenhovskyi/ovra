<script lang="ts">
// The switch on a message box that lets the agent see what the person has
// open (docs/specs/sees.md). Off: a quiet eye. On: the eye and what goes,
// such as "0003-swift6….md · lines 1–40"; a press turns it off again.
import Icon from "../shell/Icon.svelte";
import { currentView, describeView, sees } from "./sees.svelte";

let { session = null }: { session?: string | null } = $props();

const shown = $derived.by(() => {
  void sees.tick;
  return sees.on ? describeView(currentView(session)) : null;
});
</script>

{#if shown}
  <button
    type="button"
    class="sees on"
    aria-pressed="true"
    aria-label="Agent sees what you have open"
    title="{shown.title}. Press to stop."
    data-testid="sees"
    onclick={() => sees.set(false)}><Icon name="eye" small /><span class="what">{shown.label}</span></button
  >
{:else}
  <button
    type="button"
    class="btn quiet icon sm"
    aria-pressed="false"
    aria-label="Agent sees what you have open"
    title="Let the agent see the open file, its lines on screen and what you select"
    data-testid="sees"
    onclick={() => sees.set(true)}><Icon name="eye-off" /></button
  >
{/if}

<style>
  .sees {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-1);
    max-width: 13rem;
    height: var(--ctl-sm);
    padding: 0 var(--sp-2);
    font: var(--t-caption);
    color: var(--accent);
    background: var(--accent-soft);
    border: none;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  .what {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
