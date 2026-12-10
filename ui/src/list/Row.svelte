<script lang="ts">
// One task in the list, on one line: a glyph and the whole title. The state
// is the glyph's (its shape says which ask: a dot, a "?", a filled check for
// ready, an outlined one for done); its word is read to screen readers and in
// the tooltip with its time, and the open task's header says it, so the row
// keeps its width for the title (owner, 2026-12-06). Only "Starts after Keep",
// which no glyph says, shows on the open row. Its parts hang
// under it (AgentRows) and open in the centre; the glyph says the
// most urgent of the task and its parts. Work to look at (owner, 2026-12-08)
// is an eye at the row's end: bright while it waits for the person, dim when
// Ovra kept it on its own and the person has not seen it; a press on the eye
// opens the Look window. How far its plan is shows in the turning ring
// (owner, 2026-12-08; kit/progress.ts), its count in the tooltip and to
// screen readers, not as "2/5" beside the title. Folded to glyphs, the eye sits on the glyph's
// bottom left, clear of the replies dot (top right) and the state mark
// (bottom right).
import { untrack } from "svelte";
import { repliesWords } from "../agents/unread.svelte";
import { type Card, sinceText } from "../home/cards";
import { parseSteps, stepsWords } from "../kit/progress";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD, WORD_GLYPH } from "../kit/status";
import type { SessionId } from "../lib/protocol";
import { isMenuKey } from "../menu/context-menu.svelte";
import type { LookKind } from "../review/look-list";
import Icon from "../shell/Icon.svelte";
import { waits } from "./groups";
import KindIcon from "./KindIcon.svelte";
import { KINDS } from "./kinds";

let {
  card,
  selected,
  now,
  stop,
  under = false,
  quiet = false,
  replies = 0,
  look = null,
  onopen,
  onlook,
  onmenu,
  fold = null,
  keys,
}: {
  card: Card;
  selected: SessionId | "coordinator";
  now: number;
  /** The row the Tab key lands on: the selected one, else the first. */
  stop: SessionId | null;
  /** It follows the task drawn right above it: a step in. */
  under?: boolean;
  /** It stands under an open "N done" fold: smaller, fainter, a little in. */
  quiet?: boolean;
  /** Replies the person has not seen yet: a dot on the glyph's corner (`agents/unread.svelte.ts`). */
  replies?: number;
  /** Its work waits to be looked at, or was kept on its own and not seen (`review/look-list.ts`): the eye. */
  look?: LookKind | null;
  onopen: (id: SessionId) => void;
  /** A press on the eye: the Look window on this task. */
  onlook?: (id: SessionId) => void;
  /** The task's context menu, from a right click or the menu key. */
  onmenu?: (event: MouseEvent | KeyboardEvent, id: SessionId) => void;
  /**
   * The task has agents hung under it (AgentRows): a chevron at the row's end
   * folds or unfolds them by hand (owner, 2026-12-08); Left and Right do it
   * from the keyboard, as in a tree.
   */
  fold?: { open: boolean; onfold: () => void } | null;
  /** The shortcut that opens it (Mod+1…9, `row-keys.ts`): said in the tooltip, and marks the row as numbered. */
  keys?: string | undefined;
} = $props();

const glyph = $derived(WORD_GLYPH[card.word]);
const time = $derived(sinceText(card, now));
const line = $derived(card.after ?? `${WORD[card.word]}${time ? ` · ${time}` : ""}`);
const progress = $derived(parseSteps(card.steps));
const stepLine = $derived(progress ? ` · ${stepsWords(progress)}` : "");
const kindName = $derived(card.kind ? `${KINDS[card.kind].name} · ` : "");
/** The open task's replies are being read: no dot on it. */
const fresh = $derived(selected === card.id ? "" : repliesWords(replies));
const warm = $derived(waits(card));
const lookWords = $derived(
  look === "waits" ? "Ready to look at" : look === "kept" ? "Kept on its own, not looked at yet" : "",
);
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
  class:quiet
  data-row={card.id}
  data-need-lead={card.needs ? card.id : undefined}
  data-keyed={keys ? "" : undefined}
  aria-current={selected === card.id ? "page" : undefined}
  tabindex={stop === card.id ? 0 : -1}
  title="{card.title} · {kindName}{line}{stepLine}{fresh ? ` · ${fresh}` : ''}{lookWords ? ` · ${lookWords}` : ''}{keys ? ` · ${keys}` : ''}"
  onclick={(event) => {
    // The eye is the row's own mark, not a second button in it: a press on it looks, the rest opens.
    const at = event.target as Element | null;
    if (look && onlook && at?.closest("[data-eye]")) onlook(card.id);
    else if (fold && at?.closest("[data-fold]")) fold.onfold();
    else onopen(card.id);
  }}
  oncontextmenu={(event) => onmenu?.(event, card.id)}
  onkeydown={(event) => {
    if (isMenuKey(event)) onmenu?.(event, card.id);
    else if (fold && (event.code === "ArrowLeft" ? fold.open : event.code === "ArrowRight" && !fold.open)) {
      event.preventDefault();
      fold.onfold();
    }
  }}
>
  {#if card.kind}<KindIcon kind={card.kind} explained state={glyph.kind} still={glyph.still} {enter} {progress} />{:else}<StatusGlyph
      kind={glyph.kind}
      still={glyph.still}
      {enter}
      {progress}
    />{/if}
  {#if fresh}<span class="new" data-testid="row-new"></span>{/if}
  <span class="text">
    {#if card.elsewhere}<span class="repo" title="Runs in {card.elsewhere}">{card.elsewhere}</span>{/if}<span
      class="title">{card.title}</span
    >{#if fresh}<span class="visually-hidden">, {fresh}</span>{/if}
    <span class="state" class:visually-hidden={selected !== card.id || card.after === null}
      >{card.after ?? WORD[card.word]}</span
    >
  </span>
  {#if progress}<span class="visually-hidden" data-testid="row-steps">, {stepsWords(progress)}</span>{/if}
  {#if look}<span class="eye" class:kept={look === "kept"} data-eye={look} data-testid="row-eye" title={lookWords}
      ><Icon name="eye" small /><span class="visually-hidden">, {lookWords}</span></span
    >{/if}
  {#if fold}<span
      class="fold"
      class:open={fold.open}
      data-fold
      data-testid="row-fold"
      title={fold.open ? "Fold agents" : "Show agents"}
      ><Icon name="chevron" small /><span class="visually-hidden">, {fold.open ? "agents shown" : "agents folded"}</span
      ></span
    >{/if}
</button>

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
  /* Work to look at: bright while it waits, dim when kept on its own. Last on the row. */
  .eye {
    display: inline-grid;
    flex: none;
    place-items: center;
    color: var(--accent);
  }
  .eye.kept {
    color: var(--text-2);
    opacity: 0.7;
  }
  /* The agents' fold, last on the row: "›" folded, as the project fold, turning down to "˅" as they show. */
  .fold {
    display: inline-grid;
    flex: none;
    place-items: center;
    width: var(--glyph);
    margin-inline-start: auto;
    color: var(--text-3);
    rotate: -90deg;
  }
  .fold.open {
    rotate: none;
  }
  .row:hover .fold {
    color: var(--text-2);
  }
  @media (prefers-reduced-motion: no-preference) {
    .fold {
      transition: rotate var(--dur-1);
    }
  }
  :global(nav.rail) .fold {
    display: none;
  }
  /* Folded to glyphs: a small eye on the glyph's bottom left, cut out of the row's ground. */
  :global(nav.rail) .eye {
    position: absolute;
    top: calc(50% + var(--glyph) / 2 - 7px);
    left: calc(var(--lead, var(--sp-3)) - 5px);
    width: 12px;
    height: 12px;
    margin: 0;
    background: var(--mark-ground, var(--s1));
    border-radius: 50%;
  }
  :global(nav.rail) .eye :global(svg) {
    width: 10px;
    height: 10px;
    stroke-width: 2.2;
  }
  @media (forced-colors: active) {
    .eye {
      color: Highlight;
    }
    .eye.kept {
      color: GrayText;
    }
  }
  .row:hover {
    --mark-ground: color-mix(in srgb, var(--text) 7%, var(--s1));
    background: var(--hover);
  }
  @media (prefers-reduced-motion: no-preference) {
    .row {
      transition: background-color var(--dur-1);
    }
  }
  /* The open row: a fill, the same under the pointer (List.svelte slides it to the next one opened). */
  .row[aria-current="page"],
  .row[aria-current="page"]:hover {
    --mark-ground: var(--sel);
    background: var(--sel);
  }
  .text {
    display: flex;
    flex: 1;
    gap: var(--sp-2);
    align-items: baseline;
    min-width: 0;
  }
  /* The project a task started for this one runs in. */
  .repo {
    flex: none;
    max-width: 40%;
    overflow: hidden;
    color: var(--text-2);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font: var(--t-body);
    white-space: nowrap;
    text-overflow: ellipsis;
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
  .warm .state {
    color: var(--warn);
  }
  /* Ready is good news: its word takes its glyph's colour, not the warning's. */
  .ready .state {
    color: var(--accent);
  }
  /* A task that follows the one above it sits a step in: its glyph stands
     under the text of the row above (padding, glyph, gap). */
  .task.under {
    --lead: calc(var(--sp-3) + var(--glyph) + var(--sp-3));
    padding-left: var(--lead);
  }
  /* Under an open "N done" fold (owner, 2026-12-08): finished tasks read as
     secondary, a little in from the fold's chevron, 13 px text, a smaller
     glyph, a lower row (still a 28 px target) and the muted colour. */
  .task.quiet {
    --lead: calc(var(--sp-3) + var(--sp-2));
    min-height: var(--ctl-sm);
    padding-block: 2px;
    padding-left: var(--lead);
    color: var(--text-2);
    font-size: var(--fs-ui-sm);
    contain-intrinsic-block-size: auto var(--ctl-sm);
  }
  .quiet .title {
    font: inherit;
  }
  .quiet > :global([data-status]) {
    scale: 0.86;
  }
  .quiet[aria-current="page"] {
    color: var(--text);
  }
  /* Folded to glyphs (List.svelte), every glyph keeps one column. */
  :global(nav.rail) .task.quiet {
    --lead: var(--sp-3);
  }
  /* Replies not seen yet: an accent dot on the glyph's top right corner, cut out of the row's ground, so the rail shows it too. */
  .new {
    position: absolute;
    top: calc(50% - var(--glyph) / 2 - 2px);
    left: calc(var(--lead, var(--sp-3)) + var(--glyph) - 4px);
    width: 7px;
    height: 7px;
    background: var(--accent);
    border-radius: 50%;
    box-shadow: 0 0 0 2px var(--mark-ground, var(--s1));
    pointer-events: none;
  }
  @media (forced-colors: active) {
    .new {
      background: Highlight;
    }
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
