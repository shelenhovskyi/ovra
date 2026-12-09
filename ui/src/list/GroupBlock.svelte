<script lang="ts">
// A group of projects in the list (docs/specs/project-groups.md): a head with
// the group's mark and name, then its projects' blocks as ever. A group has
// no tasks of its own. Drop a project on it to put it in the group.
import type { Snippet } from "svelte";
import type { Group } from "../lib/protocol";
import type { MenuAnchor } from "../menu/context-menu.svelte";
import Icon from "../shell/Icon.svelte";
import { projectMark } from "../shell/open-projects.svelte";
import { carriesProject, dragProject, droppedProject } from "./drag";
import NameField from "./NameField.svelte";

let {
  group,
  count,
  folded,
  renaming,
  open,
  onopen,
  onfold,
  onmenu,
  onrename,
  onstartrename,
  ondropon,
  ondrag,
  children,
}: {
  group: Group;
  /** Its projects open in the window. */
  count: number;
  folded: boolean;
  renaming: boolean;
  /** Its Coordinator is in the centre. */
  open: boolean;
  /** Opens the group's Coordinator (ADR 0038). */
  onopen: () => void;
  onfold: () => void;
  onmenu: (at: MenuAnchor) => void;
  onrename: (name: string | null) => void;
  onstartrename: () => void;
  ondropon: (id: string) => void;
  /** The head is dragged (the group's first project stands for it), or the drag ended. */
  ondrag: (id: string | null) => void;
  children: Snippet;
} = $props();

let over = $state(false);
</script>

<section
  class="group-block"
  class:over
  aria-label="{group.name}, group"
  data-group={group.id}
  ondragover={(event) => {
    if (!carriesProject(event)) return;
    event.preventDefault();
    over = true;
  }}
  ondragleave={() => (over = false)}
  ondrop={(event) => {
    over = false;
    const id = droppedProject(event);
    if (!id) return;
    event.preventDefault();
    ondropon(id);
  }}
>
  <div class="ghead">
    <span class="mark" aria-hidden="true">{projectMark(group.name)}</span>
    {#if renaming}
      <NameField value={group.name} label="Name of {group.name}" onsave={onrename} />
    {:else}
      <button
        type="button"
        class="who"
        data-row="group:{group.id}"
        tabindex="-1"
        title="{group.name} Coordinator: {count} {count === 1 ? 'project' : 'projects'}"
        aria-current={open ? "page" : undefined}
        onclick={onopen}
        ondblclick={onstartrename}
        oncontextmenu={(event) => onmenu(event)}
        onkeydown={(event) => {
          if (event.code === "F2") {
            event.preventDefault();
            onstartrename();
          }
        }}
        draggable="true"
        ondragstart={(event) => {
          dragProject(event, group.projects[0] ?? "");
          ondrag(group.id);
        }}
        ondragend={() => ondrag(null)}
      >
        <span class="two"><span class="name">{group.name}</span><span class="sub">{count} {count === 1 ? "project" : "projects"}</span></span>
      </button>
      <button type="button" class="more" aria-label="More for {group.name}" title="More" onclick={(event) => onmenu(event)}
        ><Icon name="more" small /></button
      >
      <button
        type="button"
        class="fold"
        aria-expanded={!folded}
        aria-label="{folded ? 'Unfold' : 'Fold'} {group.name}"
        title={folded ? "Unfold" : "Fold"}
        onclick={onfold}><span class="chevron" class:shut={folded} aria-hidden="true"><Icon name="chevron" small /></span></button
      >
    {/if}
  </div>
  {#if !folded}<div class="inside">{@render children()}</div>{/if}
</section>

<style>
  .group-block {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: 2px;
    padding: 2px;
    background: var(--s1);
    border-radius: var(--r-lg);
    box-shadow: inset 0 0 0 1px var(--separator);
  }
  .group-block:not(:first-child) {
    margin-top: var(--sp-2);
  }
  .group-block.over {
    box-shadow: inset 0 0 0 2px var(--accent);
  }
  .ghead {
    display: flex;
    align-items: center;
    gap: 2px;
    min-height: var(--row);
    padding-inline-start: var(--sp-3);
    border-radius: var(--r-md);
  }
  .ghead:has(.who:hover) {
    background: var(--hover);
  }
  .ghead:has(.who[aria-current]) {
    background: var(--selected, var(--hover));
  }
  .mark {
    display: grid;
    flex: none;
    place-items: center;
    width: 24px;
    height: 24px;
    margin-inline-end: var(--sp-2);
    color: var(--text);
    font: var(--t-caption);
    font-weight: 600;
    background: var(--s3);
    border-radius: var(--r-sm);
  }
  .who {
    display: flex;
    flex: 1;
    align-items: center;
    min-width: 0;
    padding: var(--sp-1) 0;
    color: var(--text);
    text-align: start;
    background: transparent;
    border: 0;
    cursor: pointer;
  }
  .two {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .name,
  .sub {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .name {
    font: var(--t-small);
    font-weight: 600;
  }
  .sub {
    color: var(--text-2);
    font: var(--t-caption);
  }
  .more,
  .fold {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--ctl);
    height: var(--ctl);
    color: var(--text-2);
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  .more {
    opacity: 0;
  }
  .ghead:hover .more,
  .more:focus-visible {
    opacity: 1;
  }
  .more:hover,
  .fold:hover {
    background: var(--hover);
  }
  .chevron {
    display: inline-flex;
    transition: transform var(--dur-2) var(--ease-out);
  }
  .chevron.shut {
    transform: rotate(-90deg);
  }
  .inside {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
</style>
