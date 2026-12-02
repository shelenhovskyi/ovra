<script lang="ts">
// One task in the list: a glyph, the title and a state line (the word, since
// when, full access), then its part rows (groups.ts folds them). Only a
// word that waits for the person is warm.
import { untrack } from "svelte";
import { type Card, sinceText } from "../home/cards";
import Cut from "../kit/Cut.svelte";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD, WORD_GLYPH } from "../kit/status";
import type { SessionId } from "../lib/protocol";
import { isMenuKey } from "../menu/context-menu.svelte";
import Icon from "../shell/Icon.svelte";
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
const parts = $derived(partRows(card, selected));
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
  class:under
  data-row={card.id}
  data-need-lead={card.needs ? card.id : undefined}
  aria-current={selected === card.id ? "page" : undefined}
  tabindex={stop === card.id ? 0 : -1}
  title={card.full ? `${card.title} · Full access` : card.title}
  onclick={() => onopen(card.id)}
  oncontextmenu={(event) => onmenu?.(event, card.id)}
  onkeydown={(event) => {
    if (isMenuKey(event)) onmenu?.(event, card.id);
  }}
>
  <StatusGlyph kind={glyph.kind} still={glyph.still} {enter} />
  <span class="text">
    <span class="title">{card.title}</span>
    <span class="state">
      <Cut text={line} />
      {#if card.full}<span class="full">· <Icon name="shield-alert" small />Full access</span>{/if}
    </span>
  </span>
</button>
{#each parts as part (part.kind + part.id)}
  {#if part.kind === "more"}
    <button
      type="button"
      class="row part more"
      data-row="more:{part.id}"
      tabindex="-1"
      title="{part.count} more {part.count === 1 ? 'part' : 'parts'}"
      onclick={() => onopen(part.id)}
    >
      <StatusGlyph kind={WORD_GLYPH[part.word].kind} still={WORD_GLYPH[part.word].still} />
      <span class="name">{part.count} more {part.count === 1 ? "part" : "parts"}</span>
    </button>
  {:else if part.kind === "ready"}
    <button
      type="button"
      class="row part warm"
      data-row="ready:{part.id}"
      tabindex="-1"
      title="{part.count} parts ready"
      onclick={() => onopen(part.id)}
    >
      <StatusGlyph kind={WORD_GLYPH["ready-for-review"].kind} still={WORD_GLYPH["ready-for-review"].still} />
      <span class="name">{part.count} parts ready</span>
    </button>
  {:else}
    {@const g = WORD_GLYPH[part.word]}
    <button
      type="button"
      class="row part"
      class:warm={part.needs}
      data-row={part.id}
      aria-current={selected === part.id ? "page" : undefined}
      tabindex={stop === part.id ? 0 : -1}
      title={part.name}
      onclick={() => onopen(part.id)}
    >
      <StatusGlyph kind={g.kind} still={g.still} />
      <span class="name"><Cut text={part.name} /></span>
      <!-- A part says its state only when it differs from its task's (docs/glossary.md). -->
      {#if part.needs || part.word !== card.word}<span class="word">{part.word === "ready-for-review" ? "Ready" : WORD[part.word]}</span>{/if}
    </button>
  {/if}
{/each}

<style>
  .row {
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
  /* The list draws the open row's fill and bar (List.svelte, .mark) so they can slide. */
  .row[aria-current="page"],
  .row[aria-current="page"]:hover {
    background: transparent;
  }
  .text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }
  .title {
    overflow: hidden;
    font: var(--t-body);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .warm .title {
    font-weight: 600;
  }
  .state {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
    min-width: 0;
    color: var(--text-2);
    font: var(--t-caption);
  }
  .warm .state,
  .part.warm .word,
  .full {
    color: var(--warn);
  }
  .full {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--sp-1);
  }
  /* Parts, and a task that follows the one above it, sit a step in. */
  .part,
  .task.under {
    padding-left: var(--sp-8);
  }
  .name {
    display: flex;
    flex: 1;
    min-width: 0;
  }
  .more {
    color: var(--text-2);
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
