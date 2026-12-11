<script lang="ts">
// A group of projects in the list (docs/specs/project-groups.md): a section
// heading, then its projects' blocks as ever. The heading never takes a
// project's shape (no mark, no card, no second line; owner, 2026-12-11), so a
// group reads as a place projects sit in. A group has no tasks of its own.
// Drop a project on it to put it in the group.
import type { Snippet } from "svelte";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD, WORD_GLYPH, type Word } from "../kit/status";
import type { Group } from "../lib/protocol";
import type { MenuAnchor } from "../menu/context-menu.svelte";
import Icon from "../shell/Icon.svelte";
import { carriesProject, dragProject, droppedProject } from "./drag";
import NameField from "./NameField.svelte";

let {
  group,
  count,
  top = null,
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
  /** The most urgent state among its projects' tasks: shown only while the group is folded. */
  top?: Word | null;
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
    <button
      type="button"
      class="fold"
      aria-expanded={!folded}
      aria-label="{folded ? 'Unfold' : 'Fold'} {group.name}"
      title={folded ? "Unfold" : "Fold"}
      onclick={onfold}><span class="chevron" class:shut={folded} aria-hidden="true"><Icon name="chevron" small /></span></button
    >
    {#if renaming}
      <NameField value={group.name} label="Name of {group.name}" onsave={onrename} />
    {:else}
      <button
        type="button"
        class="who"
        data-row="group:{group.id}"
        tabindex="-1"
        title="Open the {group.name} Coordinator: {count} {count === 1 ? 'project' : 'projects'}"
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
        <span class="name">{group.name}</span>{#if folded && top}<span class="visually-hidden">, {WORD[top]}</span>{/if}
      </button>
      <span class="end">
        <button type="button" class="more" aria-label="More for {group.name}" title="More" onclick={(event) => onmenu(event)}
          ><Icon name="more" small /></button
        >
        <!-- Folded, the heading says what is inside it: the most urgent state and how many projects. -->
        {#if folded && top}
          {@const g = WORD_GLYPH[top]}
          <span class="glyph" title={WORD[top]} aria-hidden="true"><StatusGlyph kind={g.kind} still={g.still} /></span>
        {/if}
        {#if folded}<span class="count" aria-hidden="true">{count}</span>{/if}
      </span>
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
    border-radius: var(--r-md);
  }
  .group-block:not(:first-child) {
    margin-top: var(--sp-3);
  }
  .group-block.over {
    box-shadow: inset 0 0 0 2px var(--accent);
  }
  /* A section heading: small grey words over its projects, no frame. */
  .ghead {
    display: flex;
    align-items: center;
    gap: 2px;
    min-height: var(--row);
    padding-inline-end: var(--sp-1);
    border-radius: var(--r-sm);
  }
  .ghead:has(.who:hover) {
    background: var(--hover);
  }
  .ghead:has(.who[aria-current="page"]) {
    background: var(--sel);
  }
  .who {
    display: flex;
    flex: 1;
    align-items: center;
    min-width: 0;
    padding: var(--sp-1) 0;
    color: var(--text-2);
    text-align: start;
    background: transparent;
    border: 0;
    cursor: pointer;
  }
  .ghead:has(.who:hover) .who,
  .who[aria-current="page"] {
    color: var(--text);
  }
  .name {
    overflow: hidden;
    font: var(--t-caption);
    font-weight: 600;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .end {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--sp-1);
  }
  .glyph {
    display: inline-flex;
  }
  .count {
    min-width: 1ch;
    color: var(--text-3);
    font: var(--t-caption);
    font-variant-numeric: tabular-nums;
  }
  .more,
  .fold {
    display: grid;
    flex: none;
    place-items: center;
    color: var(--text-3);
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  .fold {
    width: 24px;
    height: 24px;
  }
  .more {
    width: var(--row);
    height: var(--sp-6);
    opacity: 0;
  }
  .ghead:hover .more,
  .more:focus-visible {
    opacity: 1;
  }
  .more:hover,
  .fold:hover {
    color: var(--text);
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
  /* The list folded to its glyphs: the chevron stays, the words go. */
  :global(.rail) .name,
  :global(.rail) .end {
    opacity: 0;
  }
</style>
