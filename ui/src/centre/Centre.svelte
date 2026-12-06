<script lang="ts" module>
let centres = 0;
</script>

<script lang="ts">
// The centre's frame (docs/specs/redesign-list.md, section 1): exactly one
// thing, a task or the Coordinator page. A header that never scrolls (one row:
// the title, its state and facts after it, its actions; owner 2026-12-06), the body that scrolls, and the
// dock with the one next thing. Everything sits in one column of fixed width
// in the middle, so text never runs the width of a wide window. The body
// runs the frame's whole width, so its scroll bar sits at the edge: what it
// holds keeps to the column with `--centre-inset` as its side padding (or
// scrolls by itself and fills the height, as a task's conversation does).
// `corner` holds what opens the side, at the frame's right edge when there
// is room beside the column. The body
// keeps its scroll per `place` (one per task) while the window is open.
import type { Snippet } from "svelte";
import { keepPlace } from "./scroll";

let {
  label,
  heard = false,
  place,
  title,
  trail,
  actions,
  meta,
  corner,
  body,
  dock,
}: {
  /** The page's name, for screen readers and for the header when there is no `title`. */
  label: string;
  /** The title is only read out: the selected row already shows it (the Coordinator's page). */
  heard?: boolean;
  /** Whose scroll the body keeps: "coordinator" or a session id. */
  place: string;
  title?: Snippet;
  /** Where the page sits, before the title: "Coordinator ›" and the task a part belongs to. */
  trail?: Snippet;
  actions?: Snippet;
  /** After the title, on its row: state, repositories, links; under it on a narrow centre. */
  meta?: Snippet;
  /** What opens the side ("Changes 30"), at the frame's top right. */
  corner?: Snippet;
  body: Snippet;
  dock?: Snippet;
} = $props();

const headingId = `centre-title-${++centres}`;
</script>

<section class="centre" aria-labelledby={headingId} data-testid="centre" data-place={place}>
  <!-- Not <header>/<footer>: inside the window they would read as a second banner and contentinfo. -->
  <div class="head">
    <div class="col">
      <div class="r1">
        {#if trail}<nav class="trail" aria-label="Breadcrumb">{@render trail()}</nav>{/if}
        <h2 id={headingId} class="title" class:visually-hidden={heard} title={label} tabindex="-1">
          {#if title}{@render title()}{:else}{label}{/if}
        </h2>
        {#if meta}<div class="meta">{@render meta()}</div>{/if}
        {#if actions}<span class="actions">{@render actions()}</span>{/if}
        {#if corner}<span class="corner">{@render corner()}</span>{/if}
      </div>
    </div>
  </div>
  <div class="scroll" data-testid="centre-body" use:keepPlace={place}>
    {@render body()}
  </div>
  {#if dock}
    <div class="dock" data-testid="centre-dock">
      <div class="col">{@render dock()}</div>
    </div>
  {/if}
</section>

<style>
  .centre {
    /* The conversation's width: it moves only when the side covers it. */
    --centre-col: var(--read-w);
    /* The body's side padding: its text starts and ends where the header's
       and the dock's do, and keeps --pad-panel from the frame's edge. */
    --centre-inset: max(var(--pad-panel), calc((100% - var(--centre-col)) / 2));
    /* How far code and tool output may reach past the text's right edge: up
       to --read-w-wide in all, never into the frame's own padding. 100cqi is
       the frame's width wherever this is used inside it. */
    --centre-reach: min(
      calc(var(--read-w-wide) - var(--read-w)),
      max(0px, calc((100cqi - var(--centre-col)) / 2 - var(--pad-panel)))
    );
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
    container: centre / inline-size;
    min-width: 0;
    overflow: clip;
    background: var(--s1);
  }
  .col {
    /* The hairline under the header: as wide as the text
       below it, not the column's padding (a box shadow drew it wider). */
    --rule: linear-gradient(var(--separator), var(--separator)) no-repeat;
    width: min(100%, calc(var(--centre-col) + 2 * var(--pad-panel)));
    margin-inline: auto;
    padding-inline: var(--pad-panel);
  }
  /* At the frame's top right where the column leaves room beside it, else at the end of the title's row. */
  .corner {
    flex: none;
  }
  /* Room for the corner beside the column: --read-w (768) and its padding
     (2 x 16), plus up to 168 px a side for the button and its gap. A
     container query cannot read a custom property; change both together. */
  @container centre (min-width: 1136px) {
    .corner {
      position: absolute;
      top: var(--sp-3);
      right: var(--pad-panel);
    }
  }
  .head {
    flex: none;
    min-width: 0;
    padding-block: var(--sp-3);
  }
  .head .col {
    padding-bottom: var(--sp-3);
    background: var(--rule) center bottom / calc(100% - 2 * var(--pad-panel)) 1px;
  }
  .r1,
  .meta {
    display: flex;
    align-items: center;
    gap: var(--gap-ctl);
    min-width: 0;
  }
  /* The facts sit after the title, quieter; they give way before the title does. */
  .meta {
    flex: 0 4 auto;
    margin-right: auto;
    overflow: hidden;
    color: var(--text-2);
    font: var(--t-small);
    white-space: nowrap;
  }
  /* On a narrow centre the facts take their own line under the title, and wrap there, never cut. */
  @container centre (max-width: 560px) {
    .r1:has(.meta) {
      flex-wrap: wrap;
      row-gap: var(--sp-1);
    }
    .r1:has(.meta) .title {
      flex: 1 1 0;
    }
    .meta {
      flex-wrap: wrap;
      order: 1;
      flex-basis: 100%;
      row-gap: var(--sp-1);
      white-space: normal;
    }
  }
  .title {
    flex: 0 1 auto;
    min-width: 0;
    margin: 0 auto 0 0;
    overflow: hidden;
    font: var(--t-title3);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* The way back sits before the title, quieter, and gives way first on a narrow centre. */
  .trail {
    display: flex;
    flex: 0 3 auto;
    align-items: center;
    gap: var(--sp-1);
    min-width: 0;
    overflow: hidden;
    color: var(--text-2);
    white-space: nowrap;
  }
  .title:focus:not(:focus-visible) {
    outline: 0;
  }
  .r1:has(.meta) .title {
    margin-right: 0;
  }
  /* With the title only read out, the actions keep to the right. */
  .title.visually-hidden + .actions {
    margin-left: auto;
  }
  .actions {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--gap-ctl);
  }
  .scroll {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    overflow-x: hidden;
    overflow-y: auto;
  }
  .dock {
    flex: none;
    min-width: 0;
  }
  /* In a very short window (640x400, a laptop at 200% zoom) an approval in the
     dock can be taller than the centre: the dock then scrolls, so its answers
     stay within reach instead of being cut off below the island. The body
     keeps what it needs (the log's own minimum), so the dock gives way, not
     the body: one scroll for the conversation, never a second around it.
     Only then: without an approval there the body scrolls as usual, or a
     Coordinator page with questions grew past the window and its box was cut. */
  @media (max-height: 520px) {
    .centre:has(.dock :global([data-testid="approval-box"])) .scroll {
      min-height: min-content;
    }
    .centre:has(.dock :global([data-testid="approval-box"])) .dock {
      flex-shrink: 1;
      min-height: 0;
      overflow-y: auto;
    }
  }
  /* The live line, a review's servers and the footer, each --sp-2 apart: the
     live line never sits on the composer's edge. */
  .dock .col {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding-top: var(--sp-3);
    padding-bottom: var(--pad-panel);
  }
  /* Forced colours drop the shadow that lifts the centre off the window. */
  @media (forced-colors: active) {
    .head .col {
      border-bottom: 1px solid CanvasText;
    }
  }
</style>
