<script lang="ts">
// A project's Later fold (docs/specs/later.md, owner's pick A, 2026-12-09):
// "Later · N" under its tasks, folded until the person opens it. A row is a
// dashed square, the title and, in grey, where it came from (nothing for the
// person's own). Start shows under the pointer; a press opens the row's menu
// (Start, Rename, Move to top, Drop). Drop needs no confirmation: an Undo
// line stands where the row was. Rows drag to a new order.
import { announce } from "../kit/announce.svelte";
import { pressDrag } from "../kit/press-drag";
import UndoLine from "../kit/UndoLine.svelte";
import type { LaterItem, ProjectId } from "../lib/protocol";
import { type MenuAnchor, openContextMenu } from "../menu/context-menu.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { fromWords, later, laterFold } from "./later.svelte";
import NameField from "./NameField.svelte";

let { project }: { project: ProjectId } = $props();

const { transport } = useOvra();
const store = later(transport);
const items = $derived(store.items(project));
const open = $derived(laterFold.isOpen(project));
let renaming = $state<number | null>(null);
let dropped = $state<LaterItem | null>(null);
let dragging = $state<number | null>(null);
let over = $state<number | null>(null);

async function tried(step: Promise<unknown>): Promise<void> {
  try {
    await step;
  } catch (err) {
    announce(err instanceof Error ? err.message : String(err));
  }
}

function start(item: LaterItem): void {
  dropped = null;
  void tried(store.start(project, item.id));
}

function drop(item: LaterItem): void {
  dropped = item;
  void tried(store.drop(project, item.id));
}

function undrop(): void {
  const item = dropped;
  dropped = null;
  if (item) void tried(store.undrop(project, item.id));
}

function menu(at: MenuAnchor, item: LaterItem): void {
  const first = items[0]?.id;
  openContextMenu(at, [
    { label: "Start", run: () => start(item) },
    { label: "Rename…", run: () => (renaming = item.id) },
    first !== undefined &&
      first !== item.id && { label: "Move to top", run: () => void tried(store.move(project, item.id, first)) },
    "separator",
    { label: "Drop", run: () => drop(item) },
  ]);
}

function rename(item: LaterItem, title: string | null): void {
  renaming = null;
  if (title?.trim() && title.trim() !== item.title) void tried(store.rename(project, item, title));
}

/** A press on a row may drag it (`kit/press-drag.ts`: the app's web view takes HTML drag and drop for files). */
function dragFrom(event: PointerEvent, id: number): void {
  pressDrag(event, {
    start: () => (dragging = id),
    move: (at) => (over = landing(at)?.id ?? null),
    drop: (at) => {
      const where = landing(at);
      if (where) dropOn(where.id);
    },
    end: () => {
      dragging = null;
      over = null;
    },
  });
}

/** The row under the pointer (before it), or the strip under the rows (the end); none elsewhere. */
function landing(at: Element | null): { id: number | null } | null {
  const row = at?.closest<HTMLElement>(`[data-later-of="${CSS.escape(project)}"]`);
  if (!row) return null;
  const id = row.dataset.later;
  return { id: id ? Number(id) : null };
}

function dropOn(target: number | null): void {
  const id = dragging;
  dragging = null;
  over = null;
  if (id === null || id === target) return;
  void tried(store.move(project, id, target));
}

/** The title, its note and where it came from: the row's tooltip. */
function tip(item: LaterItem): string {
  const from = fromWords(item);
  return [item.title, item.note, from && `From ${from}`].filter(Boolean).join("\n\n");
}
</script>

{#if items.length > 0 || dropped}
  <div class="later" data-testid="later">
    {#if items.length > 0}
      <button
        type="button"
        class="fold"
        data-row="later:{project}"
        tabindex="-1"
        aria-expanded={open}
        onclick={() => laterFold.toggle(project)}
        ><span class="chevron" aria-hidden="true"><Icon name="chevron" small /></span><span class="count"
          >Later · {items.length}</span
        ></button
      >
    {/if}
    {#if open}
      {#each items as item (item.id)}
        {#if renaming === item.id}
          <div class="row editing">
            <span class="square" aria-hidden="true"></span>
            <NameField value={item.title} label="Title of {item.title}" onsave={(title) => rename(item, title)} />
          </div>
        {:else}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class="row"
            class:over={over === item.id}
            data-later-of={project}
            data-later={item.id}
            onpointerdown={(event) => dragFrom(event, item.id)}
          >
            <button
              type="button"
              class="item"
              title={tip(item)}
              onclick={(event) => menu(event, item)}
              oncontextmenu={(event) => {
                event.preventDefault();
                menu(event, item);
              }}
            >
              <span class="square" aria-hidden="true"></span>
              <span class="title">{item.title}</span>
              {#if fromWords(item)}<span class="from">{fromWords(item)}</span>{/if}
            </button>
            <button type="button" class="btn sm primary go" onclick={() => start(item)}
              >Start<span class="visually-hidden"> {item.title}</span></button
            >
          </div>
        {/if}
      {/each}
      {#if dragging !== null}
        <div class="end" data-later-of={project}></div>
      {/if}
    {/if}
    {#if dropped}
      <div class="undo"><UndoLine text="Dropped “{dropped.title}”." onundo={undrop} /></div>
    {/if}
  </div>
{/if}

<style>
  .later {
    display: flex;
    flex-direction: column;
  }
  .fold,
  .item {
    display: flex;
    flex: 1;
    gap: var(--sp-3);
    align-items: center;
    min-width: 0;
    min-height: var(--row);
    padding: var(--sp-1) var(--sp-3);
    color: var(--text-2);
    font: var(--t-body);
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  .fold:hover,
  .row:hover {
    background: var(--hover);
  }
  .fold .chevron {
    display: inline-flex;
    justify-content: center;
    width: 14px;
  }
  .fold[aria-expanded="false"] .chevron {
    transform: rotate(-90deg);
  }
  .row {
    position: relative;
    display: flex;
    align-items: center;
    border-radius: var(--r-sm);
  }
  .row.over {
    box-shadow: inset 0 2px 0 var(--accent);
  }
  .row.editing {
    gap: var(--sp-3);
    min-height: var(--row);
    padding: var(--sp-1) var(--sp-3);
  }
  .item {
    color: var(--text);
  }
  .square {
    flex: none;
    width: 12px;
    height: 12px;
    border: 1.5px dashed var(--text-3);
    border-radius: 3px;
  }
  .title {
    flex: 1;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .from {
    flex: none;
    max-width: 40%;
    overflow: hidden;
    color: var(--text-3);
    font: var(--t-caption);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  /* Start shows under the pointer or the focus, over the row's end. */
  .go {
    position: absolute;
    right: var(--sp-2);
    opacity: 0;
    pointer-events: none;
  }
  .row:hover .go,
  .row:focus-within .go {
    opacity: 1;
    pointer-events: auto;
  }
  .row:hover .from,
  .row:focus-within .from {
    visibility: hidden;
  }
  .end {
    height: var(--sp-4);
  }
  .undo {
    padding: var(--sp-1) var(--sp-3);
    color: var(--text-2);
    font: var(--t-caption);
  }
</style>
