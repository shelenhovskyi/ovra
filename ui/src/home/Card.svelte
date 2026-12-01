<script lang="ts">
// One task on the board: its title, what it does now (or what came of it),
// its parts, and a state line with the word and since when. A card drawn
// outside its true column is "settled": no fill, a grey title, and a line
// that says where it goes. Only a card that truly waits for the person gets
// the warm colour.
import Cut from "../kit/Cut.svelte";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD, WORD_GLYPH } from "../kit/status";
import { type Card, type Column, settledLine, sinceText } from "./cards";

let {
  card,
  from,
  compact,
  current,
  now,
  tabindex,
  onopen,
  onmenu,
  onkeydown,
}: {
  card: Card;
  /** The column the card is drawn in. */
  from: Column;
  /** Two lines only: the title and the state line (a full board). */
  compact: boolean;
  /** Its task is open in the sheet. */
  current: boolean;
  now: number;
  tabindex: 0 | -1;
  onopen: () => void;
  onmenu: (event: MouseEvent | KeyboardEvent) => void;
  onkeydown: (event: KeyboardEvent) => void;
} = $props();

const settled = $derived(card.column !== from);
const glyph = $derived(WORD_GLYPH[card.word]);
const time = $derived(sinceText(card, now));
const line = $derived(settled ? settledLine(card, from) : card.line);
const repos = $derived(card.repos.length > 1 ? `${card.repos.length} repositories` : "");
const where = $derived(
  [card.full ? "Full access" : "", compact && card.parts.length > 0 ? `${card.parts.length} parts` : "", repos]
    .filter(Boolean)
    .join(" · "),
);
</script>

<button
  type="button"
  class="card"
  class:compact
  class:settled
  class:waits={card.column === "needs" && !settled}
  data-card={card.id}
  data-need-lead={card.column === "needs" && !settled ? card.id : undefined}
  aria-current={current ? "true" : undefined}
  {tabindex}
  onclick={onopen}
  oncontextmenu={onmenu}
  {onkeydown}
>
  <span class="title" title={card.title}>{card.title}</span>
  {#if line && (!compact || settled)}<span class="line"><Cut text={line} /></span>{/if}
  {#if !compact && card.parts.length > 0}
    <span class="parts">
      {#each card.parts as part (part.id)}
        <span class="part">
          <span class="name"><Cut text={part.name} /></span>
          <StatusGlyph kind={WORD_GLYPH[part.word].kind} still={WORD_GLYPH[part.word].still} />
          <span class="part-word">{WORD[part.word]}</span>
        </span>
      {/each}
    </span>
  {/if}
  <span class="foot">
    <span class="state">
      <StatusGlyph kind={glyph.kind} still={glyph.still} />
      <span class="word">{WORD[card.word]}{time ? ` · ${time}` : ""}</span>
    </span>
    {#if where}<span class="where"><Cut text={where} /></span>{/if}
  </span>
</button>

<style>
  .card {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: var(--sp-1);
    width: 100%;
    padding: var(--pad-panel);
    color: var(--text);
    font: inherit;
    text-align: start;
    background: var(--s1);
    border: 0;
    border-radius: var(--r-md);
    box-shadow: inset 0 0 0 1px transparent;
    cursor: pointer;
  }
  @media (prefers-reduced-motion: no-preference) {
    /* The ring fades in on the card that opens, and leaves the card before
       it at once: two lit cards would read as two open tasks. */
    .card {
      transition:
        background-color var(--dur-1) var(--ease-out),
        scale var(--dur-1) var(--ease-out);
    }
    .card[aria-current="true"] {
      transition:
        background-color var(--dur-1) var(--ease-out),
        box-shadow var(--dur-1) var(--ease-out),
        scale var(--dur-1) var(--ease-out);
    }
  }
  .card:hover {
    background: var(--s2);
  }
  /* Under a sheet a card keeps no hover: WebKit leaves it on the card the pointer pressed. */
  :global([inert]) .card:hover {
    background: var(--s1);
  }
  /* A press gives a little; motion.ts moves the card with transform, so this uses scale. */
  .card:active {
    scale: 0.99;
  }
  .card[aria-current="true"] {
    background: var(--s2);
    box-shadow: inset 0 0 0 2px var(--accent);
  }
  .card.compact {
    padding: var(--sp-3) var(--pad-panel);
  }
  .card.settled {
    background: transparent;
    box-shadow: inset 0 0 0 1px var(--separator);
  }
  .title {
    display: -webkit-box;
    overflow: hidden;
    font: var(--t-headline);
    overflow-wrap: anywhere;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }
  .compact .title {
    -webkit-line-clamp: 1;
    line-clamp: 1;
  }
  .settled .title {
    color: var(--text-2);
    font-weight: 500;
  }
  .line,
  .where,
  .name {
    display: flex;
    min-width: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  .parts {
    display: flex;
    flex-direction: column;
    margin-top: var(--sp-2);
    padding-top: var(--sp-1);
    border-top: 1px solid var(--separator);
  }
  .part {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-height: var(--ctl-sm);
    color: var(--text-2);
    font: var(--t-small);
  }
  .name {
    flex: 1;
  }
  /* The parts' glyphs share one x: room for the longest word ("Ready for review") on one line. */
  .part-word {
    flex: none;
    width: 8.5em;
    white-space: nowrap;
  }
  .foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-3);
    margin-top: var(--sp-2);
  }
  .compact .foot {
    margin-top: var(--sp-1);
  }
  .state {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--sp-2);
    color: var(--text-2);
    font: var(--t-small);
    font-variant-numeric: tabular-nums;
  }
  .waits .state {
    color: var(--waits);
    font-weight: 600;
  }
  .where {
    justify-content: flex-end;
    font: var(--t-caption);
  }
  /* Forced colours drop fills and shadows: an edge shows the card, a thick one the open task. */
  @media (forced-colors: active) {
    .card {
      border: 1px solid CanvasText;
    }
    .card.settled {
      border-style: dashed;
    }
    .card[aria-current="true"] {
      outline: 2px solid Highlight;
      outline-offset: -2px;
    }
  }
</style>
