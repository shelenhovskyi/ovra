<script lang="ts">
// Which part of a split task a side tab shows (Changes, Files, Terminal,
// Parts): one line however many parts there are, "‹ name ▾ 2 of 8 ›". The
// arrows step through the parts in order; the name opens all of them as a
// menu, each with its glyph or its count of changed files. The owner picked
// this over a row of capsules that took half the side (2026-12-06).
import { inside } from "../kit/inside";
import Popover from "../kit/Popover.svelte";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import type { GlyphKind } from "../kit/status";
import type { SessionId } from "../lib/protocol";
import Icon from "../shell/Icon.svelte";

let {
  label,
  parts,
  shown,
  all,
  name,
  hover,
  glyph,
  count,
  onpick,
}: {
  /** The group's name for assistive technology: "Parts", "Changes of", "Commands of". */
  label: string;
  parts: readonly SessionId[];
  shown: SessionId | null;
  /** Where `shown` may be none: the words for the whole task ("All parts"), first in the menu. */
  all?: string;
  name: (id: SessionId) => string;
  hover: (id: SessionId) => string;
  glyph?: (id: SessionId) => { kind: GlyphKind; still?: boolean };
  count?: (id: SessionId) => number;
  onpick: (id: SessionId | null) => void;
} = $props();

let open = $state(false);
const at = $derived(shown === null ? -1 : parts.indexOf(shown));

function step(by: number): void {
  const next = parts[at + by];
  if (next) onpick(next);
}

function choose(id: SessionId | null): void {
  open = false;
  onpick(id);
}
</script>

<div class="picker" role="group" aria-label={label}>
  <button
    type="button"
    class="btn sm quiet icon"
    aria-label="Previous agent"
    disabled={at <= 0}
    onclick={() => step(-1)}><Icon name="chevron-left" small /></button
  >
  <button
    type="button"
    class="btn sm pick"
    aria-haspopup="menu"
    aria-expanded={open}
    title={shown ? hover(shown) : all}
    data-testid="part-pick"
    onclick={() => (open = !open)}
    >{#if shown && glyph}{@const g = glyph(shown)}<StatusGlyph kind={g.kind} still={g.still} />{/if}<span class="name"
      >{shown ? name(shown) : all}</span
    ><Icon name="chevron" small /></button
  >
  {#if at >= 0}<span class="of">{at + 1} of {parts.length}</span>{/if}
  <button
    type="button"
    class="btn sm quiet icon"
    aria-label="Next agent"
    disabled={at >= parts.length - 1}
    onclick={() => step(1)}><Icon name="chevron-right" small /></button
  >
  {#if open}
    <div class="place" {@attach inside}>
      <Popover label={label} onclose={() => (open = false)}>
        <div role="menu" aria-label={label}>
          {#if all}
            <button type="button" role="menuitemradio" aria-checked={shown === null} onclick={() => choose(null)}
              ><span class="tick">{#if shown === null}<Icon name="check" small />{/if}</span><span class="name">{all}</span
              ></button
            >
          {/if}
          {#each parts as each (each)}
            {@const files = count?.(each) ?? 0}
            <button
              type="button"
              role="menuitemradio"
              aria-checked={each === shown}
              title={hover(each)}
              onclick={() => choose(each)}
              ><span class="tick"
                >{#if glyph}{@const g = glyph(each)}<StatusGlyph kind={g.kind} still={g.still} />{:else if each === shown}<Icon
                    name="check"
                    small
                  />{/if}</span
              ><span class="name">{name(each)}</span>{#if files > 0}<span class="n">{files}</span>{/if}</button
            >
          {/each}
        </div>
      </Popover>
    </div>
  {/if}
</div>

<style>
  /* One line; the name takes what the arrows and "2 of 8" leave, and is cut, never the line. */
  .picker {
    position: relative;
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--sp-1);
    min-width: 0;
  }
  /* The arrows are quiet: their ink, not their square, stands on the line the text under them starts at
     (the chevron's lines take the middle of its icon square, --sp-1 in from each side). */
  .picker > .icon:first-child {
    margin-inline-start: calc((var(--ctl-sm) - var(--icon-sm)) / -2 - var(--sp-1));
  }
  .picker > .icon:last-of-type {
    margin-inline-end: calc((var(--ctl-sm) - var(--icon-sm)) / -2 - var(--sp-1));
  }
  .pick {
    flex: 1 1 auto;
    min-width: 0;
    justify-content: flex-start;
    text-align: start;
  }
  .pick > :global(svg:last-child) {
    flex: none;
    margin-inline-start: auto;
    color: var(--text-2);
  }
  .name {
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .of {
    flex: none;
    padding-inline: var(--sp-1);
    font: var(--t-small);
    color: var(--text-2);
    white-space: nowrap;
  }
  .place {
    position: absolute;
    top: 100%;
    right: 0;
    left: 0;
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
    grid-template-columns: var(--icon-sm) minmax(0, 1fr) auto;
    gap: var(--sp-2);
    align-items: center;
    min-height: var(--row);
    padding: 0 var(--sp-2);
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
  .n {
    color: var(--text-2);
  }
</style>
