<script lang="ts">
// One task in the list, on one line: a glyph and the whole title. The state
// is the glyph's (its shape says which ask: a dot, a "?", a check); its word
// shows only on the open row, and is read to screen readers and in the
// tooltip with its time (owner, 2026-12-04, design-leads 1A). Then all its parts.
import { untrack } from "svelte";
import { type Card, sinceText } from "../home/cards";
import Cut from "../kit/Cut.svelte";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD, WORD_GLYPH } from "../kit/status";
import type { SessionId } from "../lib/protocol";
import { isMenuKey } from "../menu/context-menu.svelte";
import { partRows, waits } from "./groups";

let {
  card,
  selected,
  now,
  stop,
  under = false,
  onopen,
  onmenu,
}: {
  card: Card;
  selected: SessionId | "coordinator";
  now: number;
  /** The row the Tab key lands on: the selected one, else the first. */
  stop: SessionId | null;
  /** It follows the task drawn right above it: a step in. */
  under?: boolean;
  onopen: (id: SessionId) => void;
  /** The task's context menu, from a right click or the menu key. */
  onmenu?: (event: MouseEvent | KeyboardEvent, id: SessionId) => void;
} = $props();

const glyph = $derived(WORD_GLYPH[card.word]);
const time = $derived(sinceText(card, now));
const line = $derived(card.after ?? `${WORD[card.word]}${time ? ` · ${time}` : ""}`);
const parts = $derived(partRows(card));
const warm = $derived(waits(card));
/**
 * The glyph pops in when the task became ready or done a moment ago: while
 * the row is shown, or as it is drawn anew in another group. A state that
 * only arrives with the window's loading is old news and stays still.
 */
const justNow = () => card.since !== null && Date.now() - card.since < 3000;
let shownKind = untrack(() => glyph.kind);
let enter = $state(untrack(justNow));
$effect.pre(() => {
  const kind = glyph.kind;
  untrack(() => {
    if (kind === shownKind) return;
    shownKind = kind;
    enter = (kind === "ready" || kind === "done") && justNow();
  });
});
</script>

<button
  type="button"
  class="row task"
  class:warm
  class:ready={card.word === "ready-for-review"}
  class:under
  data-row={card.id}
  data-need-lead={card.needs ? card.id : undefined}
  aria-current={selected === card.id ? "page" : undefined}
  tabindex={stop === card.id ? 0 : -1}
  title="{card.title} · {line}"
  onclick={() => onopen(card.id)}
  oncontextmenu={(event) => onmenu?.(event, card.id)}
  onkeydown={(event) => {
    if (isMenuKey(event)) onmenu?.(event, card.id);
  }}
>
  <StatusGlyph kind={glyph.kind} still={glyph.still} {enter} />
  <span class="text">
    <span class="title">{card.title}</span>
    <span class="state" class:visually-hidden={selected !== card.id || (!warm && card.after === null)}
      >{card.after ?? WORD[card.word]}</span
    >
  </span>
</button>
{#each parts as part (part.id)}
    {@const g = WORD_GLYPH[part.word]}
    <button
      type="button"
      class="row part"
      class:warm={part.needs}
      class:ready={part.word === "ready-for-review"}
      data-row={part.id}
      aria-current={selected === part.id ? "page" : undefined}
      tabindex={stop === part.id ? 0 : -1}
      title="{part.name} · {part.word === "ready-for-review" ? "Ready" : WORD[part.word]}"
      onclick={() => onopen(part.id)}
    >
      <StatusGlyph kind={g.kind} still={g.still} />
      <span class="name"><Cut text={part.name} /></span>
      <!-- A part says its state only when it differs from its task's (docs/glossary.md). -->
      {#if part.needs || part.word !== card.word}<span class="word" class:visually-hidden={selected !== part.id}>{part.word === "ready-for-review" ? "Ready" : WORD[part.word]}</span>{/if}
    </button>
{/each}

<style>
  .row {
    /* StatusGlyph's width. */
    --glyph: 14px;
    position: relative;
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--sp-3);
    width: 100%;
    min-height: var(--row);
    padding: var(--sp-1) var(--sp-3);
    color: var(--text);
    font: var(--t-small);
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
    /* Rows out of sight skip style and layout: a box that opens over the
       window recalculates the style of all of it, and many tasks made that slow. */
    content-visibility: auto;
    contain-intrinsic-block-size: auto var(--row);
  }
  .row:hover {
    background: var(--s2);
  }
  @media (prefers-reduced-motion: no-preference) {
    .row {
      transition: background-color var(--dur-1);
    }
  }
  /* The open row: a fill, the same under the pointer (List.svelte slides it to the next one opened). */
  .row[aria-current="page"],
  .row[aria-current="page"]:hover {
    background: var(--sel);
  }
  .text {
    display: flex;
    flex: 1;
    gap: var(--sp-2);
    align-items: baseline;
    min-width: 0;
  }
  .title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font: var(--t-body);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .warm .title {
    font-weight: 600;
  }
  .state {
    flex: none;
    max-width: 50%;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    color: var(--text-2);
    font: var(--t-caption);
  }
  .warm .state,
  .part.warm .word {
    color: var(--warn);
  }
  /* Ready is good news: its word takes its glyph's colour, not the warning's. */
  .ready .state,
  .part.ready .word {
    color: var(--accent);
  }
  /* Parts, and a task that follows the one above it, sit a step in: their
     glyph stands under the text of the row above (padding, glyph, gap). */
  .part,
  .task.under {
    padding-left: calc(var(--sp-3) + var(--glyph) + var(--sp-3));
  }
  .name {
    display: flex;
    flex: 1;
    min-width: 0;
  }
  .word {
    flex: none;
    color: var(--text-2);
    font: var(--t-caption);
  }
  /* Forced colours drop the fill and the bar: the open row keeps an outline and a bar in Highlight. */
  @media (forced-colors: active) {
    .row[aria-current="page"]:not(:focus-visible) {
      /* Thin and inside, and not while focused: the focus ring is the 2 px ring outside. */
      outline: 1px solid Highlight;
      outline-offset: -1px;
    }
  }
</style>
