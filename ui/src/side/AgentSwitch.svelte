<script lang="ts">
// Which of a split task's agents a side tab shows, in the side's own header (owner picked A, 2026-12-07):
// the agent's name with a chevron, and beside it how many others work now. Either opens one menu of the
// task's agents, each with its state in words and how many files it changed; "All agents" comes first where
// the tab can show them all. It replaced "‹ name ▾ 2 of 8 ›" under the header; on Agents, "‹ All agents" before it goes back to the list (2026-12-08).
import { inside } from "../kit/inside";
import Popover from "../kit/Popover.svelte";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD, WORD_GLYPH, type Word } from "../kit/status";
import type { SessionId } from "../lib/protocol";
import Icon from "../shell/Icon.svelte";

let {
  label,
  agents,
  shown,
  all,
  name,
  hover,
  word,
  files,
  lead = false,
  onpick,
}: {
  /** The menu's name for assistive technology: "Agents", "Changes of", "Commands of". */
  label: string;
  agents: readonly SessionId[];
  shown: SessionId | null;
  /** Where `shown` may be none: the words for the whole task ("All agents"), first in the menu. */
  all?: string;
  name: (id: SessionId) => string;
  hover: (id: SessionId) => string;
  word: (id: SessionId) => Word;
  /** How many files each changed, where the tab is about changes. */
  files?: (id: SessionId) => number;
  /** First in the header, in the title's place: its text starts where a title's would. */
  lead?: boolean;
  onpick: (id: SessionId | null) => void;
} = $props();

let open = $state(false);
const working = (w: Word) => w === "working" || w === "background";
/** The others at work now, beside one agent's name; with none picked the list or rail already says it. */
const more = $derived(shown ? agents.filter((a) => a !== shown && working(word(a))).length : 0);

function choose(id: SessionId | null): void {
  open = false;
  onpick(id);
}

function stateLine(id: SessionId): string {
  const n = files?.(id) ?? 0;
  return n > 0 ? `${WORD[word(id)]} · ${n} ${n === 1 ? "file" : "files"}` : WORD[word(id)];
}
</script>

<div class="switch" class:lead data-testid="agent-switch">
  <button
    type="button"
    class="btn sm quiet pick"
    aria-haspopup="menu"
    aria-expanded={open}
    aria-label="{label}: {shown ? name(shown) : all}"
    title={shown ? hover(shown) : all}
    data-testid="part-pick"
    onclick={() => (open = !open)}
    >{#if shown}{@const g = WORD_GLYPH[word(shown)]}<StatusGlyph kind={g.kind} still={g.still} />{/if}<span class="name"
      >{shown ? name(shown) : all}</span
    ><Icon name="chevron" small /></button
  >
  {#if more > 0}<button
      type="button"
      class="btn sm quiet more"
      aria-haspopup="menu"
      aria-expanded={open}
      data-testid="agents-more"
      onclick={() => (open = !open)}>{more} more working</button
    >{/if}
  {#if open}
    <div class="place" {@attach inside}>
      <Popover {label} onclose={() => (open = false)}>
        <div role="menu" aria-label={label}>
          {#if all}
            <button type="button" role="menuitemradio" aria-checked={shown === null} onclick={() => choose(null)}
              ><span class="tick">{#if shown === null}<Icon name="check" small />{/if}</span><span class="name">{all}</span
              ></button
            >
          {/if}
          {#each agents as each (each)}
            {@const g = WORD_GLYPH[word(each)]}
            <button
              type="button"
              role="menuitemradio"
              aria-checked={each === shown}
              title={hover(each)}
              onclick={() => choose(each)}
              ><span class="tick"><StatusGlyph kind={g.kind} still={g.still} /></span><span class="two"
                ><span class="name">{name(each)}</span><span class="n">{stateLine(each)}</span></span
              ></button
            >
          {/each}
        </div>
      </Popover>
    </div>
  {/if}
</div>

<style>
  /* In the header's line: the name takes what is left and is cut, never the line or "2 more working". */
  .switch {
    display: flex;
    /* From nothing: it takes the line's room left, never a line of its own. */
    flex: 1 1 0;
    align-items: center;
    gap: var(--sp-1);
    min-width: 0;
  }
  .lead .pick {
    margin-inline-start: calc(-1 * var(--btn-pad));
  }
  /* The name reads as the header's title, not as a quiet button's words. */
  .pick .name {
    color: var(--text);
  }
  .switch .pick {
    flex: 0 1 auto;
    gap: var(--sp-2);
    min-width: 0;
    font: var(--t-headline);
    color: var(--text);
  }
  .pick > :global(svg:last-child) {
    flex: none;
    color: var(--text-2);
  }
  .more {
    flex: none;
    color: var(--text-2);
    white-space: nowrap;
  }
  .name {
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .place {
    position: absolute;
    top: 100%;
    right: var(--pad-panel);
    left: var(--pad-panel);
    z-index: 3;
    margin-top: var(--sp-1);
  }
  [role="menu"] {
    display: flex;
    flex-direction: column;
    max-height: 60vh;
    overflow: auto;
  }
  [role="menuitemradio"] {
    display: grid;
    grid-template-columns: var(--icon-sm) minmax(0, 1fr);
    gap: var(--sp-2);
    align-items: center;
    min-height: var(--row);
    padding: var(--sp-1) var(--sp-2);
    font: var(--t-small);
    color: var(--text);
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
  }
  [role="menuitemradio"]:hover,
  [role="menuitemradio"]:focus-visible,
  [role="menuitemradio"][aria-checked="true"] {
    background: var(--sel);
  }
  .tick {
    display: inline-flex;
    justify-content: center;
  }
  /* The name, and under it where it stands: whole names fit the side's width. */
  .two {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .n {
    font: var(--t-caption);
    color: var(--text-2);
  }
</style>
