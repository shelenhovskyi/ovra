<script lang="ts" module>
let centres = 0;
</script>

<script lang="ts">
// The centre's frame (docs/specs/redesign-list.md, section 1): exactly one
// thing, a task or the Coordinator page. A header that never scrolls (the title
// on its row after the way back; the state, facts and actions on the row under
// it while something there shows, else the actions stay on the title's row;
// owner 2026-12-06), the body that scrolls, and the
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
  /** Whose scroll the body keeps: "coordinator" or a session id. */
  place: string;
  title?: Snippet;
  /** The way back, before the title: a chevron to the Coordinator, or to the task a part belongs to. */
  trail?: Snippet;
  actions?: Snippet;
  /** After the title, on its row: state, repositories, links; icons only on a narrow centre. */
  meta?: Snippet;
  /** What opens the side ("Changes 30"), at the frame's top right. */
  corner?: Snippet;
  body: Snippet;
  dock?: Snippet;
} = $props();

const headingId = `centre-title-${++centres}`;
</script>

<section class="centre" aria-labelledby={headingId} data-testid="centre" data-place={place} data-drop-area>
  <!-- Not <header>/<footer>: inside the window they would read as a second banner and contentinfo. -->
  <div class="head">
    <div class="col">
      <div class="rows">
        {#if trail}<nav class="trail" aria-label="Breadcrumb">{@render trail()}</nav>{/if}
        <h2 id={headingId} class="title" title={label} tabindex="-1">
          {#if title}{@render title()}{:else}{label}{/if}
        </h2>
        {#if meta}<div class="meta" data-testid="centre-meta">{@render meta()}</div>{/if}
        {#if actions}<span class="actions">{@render actions()}</span>{/if}
        {#if corner}<span class="corner">{@render corner()}</span>{/if}
      </div>
    </div>
  </div>
  <div class="scroll" data-testid="centre-body" use:keepPlace={place}>
    <!-- One child, so a conversation can lay the body out from its end (kit/end-box.ts). -->
    <div class="scroll-body">{@render body()}</div>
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
  /* Nothing under the line: the body starts at it, so text scrolls right up to the line,
     never cut off at a strip of blank under it (owner, 2026-12-09). The room above the
     first line at rest is the body's own, --scroll-start, inside what scrolls. */
  .head {
    flex: none;
    min-width: 0;
    padding-top: var(--sp-3);
  }
  .head .col {
    padding-bottom: var(--sp-3);
    background: var(--rule) center bottom / calc(100% - 2 * var(--pad-panel)) 1px;
  }
  /* The title's row: the way back, the title, then (with nothing to show
     under it) the actions, and the side's switch. The row under it starts
     under the title's first letter: its state and facts, the actions at its end. */
  .rows {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto auto;
    row-gap: var(--sp-1);
    align-items: center;
  }
  .trail {
    grid-area: 1 / 1;
    display: flex;
    align-items: center;
    gap: var(--sp-1);
    margin-right: var(--gap-ctl);
    color: var(--text-2);
    white-space: nowrap;
  }
  .title {
    grid-area: 1 / 2;
    min-width: 0;
    margin: 0;
    overflow: hidden;
    font: var(--t-title3);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title:focus:not(:focus-visible) {
    outline: 0;
  }
  .actions,
  .meta {
    display: flex;
    align-items: center;
    gap: var(--gap-ctl);
    min-width: 0;
  }
  .actions {
    grid-area: 1 / 3;
    margin-left: var(--gap-ctl);
  }
  .corner {
    grid-area: 1 / 4;
    margin-left: var(--gap-ctl);
  }
  /* The facts sit under the title, quieter, never cut. */
  .meta {
    grid-area: 2 / 2;
    color: var(--text-2);
    font: var(--t-small);
    white-space: nowrap;
  }
  .rows:has(> .meta > :not(.visually-hidden)) > .actions {
    grid-area: 2 / 3 / 3 / 5;
    justify-self: end;
  }
  /* Nothing shows there (what waits is said in the dock): no row of its own. */
  .rows:not(:has(> .meta > :not(.visually-hidden))) > .meta {
    grid-area: 1 / 2;
    width: 0;
  }
  /* At the frame's top right where the column leaves room beside it.
     Room for it beside the column: --read-w (768) and its padding
     (2 x 16), plus up to 168 px a side for the button and its gap. A
     container query cannot read a custom property; change both together. */
  @container centre (min-width: 1136px) {
    .corner {
      position: absolute;
      top: var(--sp-3);
      right: var(--pad-panel);
    }
  }
  .scroll {
    --scroll-start: var(--sp-3);
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    /* Room under the last line: the conversation's end reads as its end, not cut off by the reply box or frozen
       (owner, 2026-12-07 and 2026-12-08). Inside the box that scrolls, so scrolled text passes through it right
       up to the dock. */
    padding-top: var(--scroll-start);
    padding-bottom: var(--scroll-end-chat);
    overflow-x: hidden;
    overflow-y: auto;
  }
  /* The body's one child: as tall as what it holds, at least the body's height. */
  .scroll-body {
    display: flex;
    flex: 1 0 auto;
    flex-direction: column;
  }
  /* A task's log scrolls by itself and keeps that room inside it: here it would be a band of
     blank that cut the text off above the reply box (owner, 2026-12-07). */
  .scroll:has(:global([data-testid="transcript"])) {
    padding-block: 0;
  }
  /* ...and fills the body's height, giving way to the reply box. */
  .scroll:has(:global([data-testid="transcript"])) > .scroll-body {
    flex-shrink: 1;
    min-height: 0;
  }
  .dock {
    flex: none;
    min-width: 0;
  }
  /* In a very short window (640x400, a laptop at 200% zoom) an approval
     in the dock can be taller than the centre: the dock then scrolls, so its answers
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
     live line never sits on the composer's edge. The reply box keeps close to
     the island's foot, as in the Claude app (owner, 2026-12-06): --sp-2 below.
     Nothing above it: the conversation scrolls right up to the box, never cut
     off at a band of blank over it (owner, 2026-12-07, at most 1-2 px); the
     room under its last line is the body's own. */
  .dock .col {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding-bottom: var(--sp-2);
  }
  /* Forced colours drop the shadow that lifts the centre off the window. */
  @media (forced-colors: active) {
    .head .col {
      border-bottom: 1px solid CanvasText;
    }
  }
</style>
