<script lang="ts">
// The "+N" tile's list (owner's design, R5): the open projects with nothing
// going on, by name, then the projects the core knows that are not open; the
// focus is in its search field already. A pick opens the project: it stands
// on the rail while it is the window's, and goes back to "+N" once it is
// quiet and another is open.
import Popover from "../../kit/Popover.svelte";
import type { Project } from "../../lib/protocol";
import ProjectMark from "../../shell/ProjectMark.svelte";

let {
  anchor,
  tucked,
  others,
  onpick,
  onclose,
}: {
  /** The tile the list opens beside. */
  anchor: HTMLElement;
  tucked: Project[];
  others: Project[];
  onpick: (project: Project) => void;
  onclose: () => void;
} = $props();

let query = $state("");
const match = (p: Project) => p.name.toLowerCase().includes(query.trim().toLowerCase());
const shown = $derived(tucked.filter(match));
const rest = $derived(others.filter(match));
const at = $derived.by(() => {
  const box = anchor.getBoundingClientRect();
  const height = Math.min(360, window.innerHeight - 16);
  return { left: box.right + 8, top: Math.max(8, Math.min(box.top - 8, window.innerHeight - height - 8)) };
});

/** Down from the field goes to the first name; Up and Down walk the names; Enter in the field opens the first. */
function onkeydown(event: KeyboardEvent): void {
  const box = event.currentTarget as HTMLElement;
  const stops = [...box.querySelectorAll<HTMLElement>("input, [data-pick]")];
  const now = stops.indexOf(document.activeElement as HTMLElement);
  if (event.code === "Enter" && document.activeElement?.tagName === "INPUT") {
    const first = shown[0] ?? rest[0];
    if (first) {
      event.preventDefault();
      onpick(first);
    }
    return;
  }
  if (event.code !== "ArrowDown" && event.code !== "ArrowUp") return;
  event.preventDefault();
  stops[Math.max(0, Math.min(stops.length - 1, now + (event.code === "ArrowDown" ? 1 : -1)))]?.focus();
}
</script>

<div class="place" style:left="{at.left}px" style:top="{at.top}px">
  <Popover label="Projects" {onclose}>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="inner" {onkeydown}>
      <input class="find" type="search" placeholder="Find a project" aria-label="Find a project" bind:value={query} />
      <ul aria-label="Quiet projects">
        {#each shown as project (project.id)}{@render pick(project)}{/each}
      </ul>
      {#if rest.length > 0}
        <ul class="more" aria-label="Not open">
          {#each rest as project (project.id)}{@render pick(project)}{/each}
        </ul>
      {/if}
      {#if shown.length === 0 && rest.length === 0}<p class="none">No project by that name</p>{/if}
    </div>
  </Popover>
</div>

{#snippet pick(project: Project)}
  <li>
    <button type="button" class="row" data-pick tabindex="-1" onclick={() => onpick(project)}
      ><ProjectMark {project} small /><span class="name">{project.name}</span></button
    >
  </li>
{/snippet}

<style>
  .place {
    position: fixed;
    z-index: 40;
    width: 236px;
  }
  .inner {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    max-height: 344px;
    overflow: auto;
  }
  .find {
    height: var(--ctl);
    padding: 0 var(--sp-3);
    color: var(--text);
    font: inherit;
    background: var(--s3);
    border: 0;
    border-radius: var(--r-sm);
  }
  ul {
    display: flex;
    flex-direction: column;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .more {
    padding-top: var(--sp-1);
    border-top: 1px solid var(--separator);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    width: 100%;
    min-height: var(--row);
    padding: 0 var(--sp-2);
    color: var(--text);
    font: inherit;
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  .row:hover,
  .row:focus-visible {
    background: var(--hover);
  }
  .name {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .none {
    margin: 0;
    padding: var(--sp-2);
    color: var(--text-2);
  }
</style>
