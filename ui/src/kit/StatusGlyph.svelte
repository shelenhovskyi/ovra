<script lang="ts">
// One of the status glyphs (./status.ts). Decorative: the word beside
// it says the state, so it is never told by colour or shape alone.
// A working task with a plan draws how far it is in the ring itself (owner,
// 2026-12-08, in place of a "2/5" beside the title): the one arc that turns
// is as long as the share of steps done. With every step done the arc closes
// to a ring with a small gap that keeps turning, and a check stands inside:
// apart from Done (a closed grey ring) by the gap, from Ready by the empty middle.
import { keepTurning, SPIN_MS } from "./keep-turning";
import { arcShare, type Progress } from "./progress";
import type { GlyphKind } from "./status";

let {
  kind,
  still = false,
  enter = false,
  progress = null,
}: {
  kind: GlyphKind;
  still?: boolean;
  /** The state is new: a ready or done glyph pops in and its check draws (not under reduced motion). */
  enter?: boolean;
  /** How far the task's plan is: drawn while it works (not queued). */
  progress?: Progress | null;
} = $props();

/** Circumference of the ring: radius 6 in the 14 px box, 2 px wide, as the border it replaces. */
const RING = 2 * Math.PI * 6;
const drawn = $derived(kind === "working" && !still && progress !== null && progress.total > 0 ? progress : null);
const all = $derived(drawn !== null && drawn.done >= drawn.total);
const arc = $derived(drawn === null ? 0 : RING * arcShare(drawn));

/**
 * Every working ring turns in step with the clock: one drawn again (its
 * line re-rendered, its state back to working) goes on where it would be,
 * not from the top with a jump (owner, 2026-12-06: the ring jerked).
 */
const phase = `-${Date.now() % SPIN_MS}ms`;
</script>

{#if drawn}<span
    {@attach keepTurning}
    class="glyph working plan"
    class:all
    data-status={kind}
    data-progress="{drawn.done}/{drawn.total}"
    aria-hidden="true"
    ><svg class="turn" viewBox="0 0 14 14" focusable="false" style:animation-delay={phase}
      ><circle class="track" cx="7" cy="7" r="6" /><circle
        class="arc"
        cx="7"
        cy="7"
        r="6"
        transform="rotate(-90 7 7)"
        stroke-dasharray="{arc.toFixed(2)} {RING.toFixed(2)}"
      /></svg
    >{#if all}<svg class="check" viewBox="0 0 14 14" focusable="false"><path d="M4.6 7.2 6.3 8.8 9.4 5.4" /></svg
      >{/if}</span
  >{:else if kind === "working" && !still}<span
    {@attach keepTurning}
    class="glyph working"
    data-status={kind}
    aria-hidden="true"
    style:animation-delay={phase}
  ></span>{:else}<span
    class="glyph {kind}"
    class:still
    class:enter
    data-status={kind}
    aria-hidden="true"
    >{#if kind === "working" && still}<svg viewBox="0 0 14 14" focusable="false"
        ><circle cx="7" cy="7" r="6" /><path d="M7 4v3.4l2.2 1.4" /></svg
      >{/if}</span
  >{/if}

<style>
  .glyph {
    position: relative;
    display: inline-block;
    flex: none;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    box-sizing: border-box;
  }
  .working {
    border: 2px solid var(--accent-soft);
    border-top-color: var(--accent);
    animation: spin 1.1s linear infinite;
    /* Its own layer: the ring turns on the compositor, never redrawn with the text beside it. */
    will-change: transform;
  }
  /* With a plan: the ring is drawn, and only the arc's layer turns (the check stands upright). */
  .working.plan {
    border: 0;
    animation: none;
    will-change: auto;
  }
  .plan svg {
    position: absolute;
    inset: 0;
    width: 14px;
    height: 14px;
    fill: none;
  }
  .plan .turn {
    animation: spin 1.1s linear infinite;
    will-change: transform;
  }
  .plan .track,
  .plan .arc {
    stroke-width: 2;
  }
  .plan .track {
    stroke: var(--accent-soft);
  }
  .plan .arc {
    stroke: var(--accent);
    transition: stroke-dasharray var(--dur-3) var(--ease-out);
  }
  .plan .check path {
    stroke: var(--accent);
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  /*
   * Queued (or waiting for the plan, or to try again): a small clock, so it
   * reads "waits, not yet" and never as a spinner that stopped (owner,
   * 2026-12-09: the dashed ring looked like a frozen loader).
   */
  .working.still {
    border: 0;
    animation: none;
    will-change: auto;
  }
  .still svg {
    position: absolute;
    inset: 0;
    width: 14px;
    height: 14px;
    fill: none;
    stroke: var(--text-3);
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  /* What waits for the person is a diamond (owner's rail design, R10): told from Ready's round dot by
     its shape, not by colour alone. */
  .needs-you,
  .asks {
    background: var(--waits-fill);
    border-radius: 0;
    clip-path: polygon(50% 0, 100% 50%, 50% 100%, 0 50%);
  }
  /* A question: the same dot with a "?", so a row without its word still says which ask it is. */
  .asks::after {
    content: "?";
    position: absolute;
    inset: 0;
    color: var(--s0);
    font: 700 10px / 14px var(--font);
    text-align: center;
  }
  .ready {
    background: var(--accent);
  }
  .done,
  .discarded {
    border: 1.5px solid var(--text-3);
  }
  /* Stopped: the square of a stop button. */
  .stopped {
    border-radius: 3px;
    border: 3px solid transparent;
    background: var(--text-3) content-box;
  }
  .ready::after,
  .done::after {
    content: "";
    position: absolute;
    left: 4.5px;
    top: 2px;
    width: 3px;
    height: 6px;
    border: solid var(--accent-ink);
    border-width: 0 2px 2px 0;
    transform: rotate(45deg);
  }
  .done::after {
    left: 3.5px;
    top: 1.5px;
    border-color: var(--text-3);
  }
  .failed {
    background: var(--danger-soft);
    border: 1.5px solid var(--danger);
  }
  /* A "!" inside: failed reads by shape too, not by red alone. */
  .failed::after {
    content: "";
    position: absolute;
    left: 50%;
    top: 2.5px;
    width: 2px;
    height: 4.5px;
    margin-left: -1px;
    border-radius: 1px;
    background: var(--danger);
    box-shadow: 0 6px 0 -0.25px var(--danger);
  }
  .enter.ready,
  .enter.done {
    animation: pop var(--dur-3) var(--ease-out);
  }
  .enter.ready::after,
  .enter.done::after {
    animation: pop-check var(--dur-3) var(--ease-out) calc(var(--dur-3) / 2) backwards;
  }
  @keyframes pop {
    from {
      opacity: 0;
      transform: scale(0.7);
    }
  }
  @keyframes pop-check {
    from {
      opacity: 0;
    }
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .working,
    .plan .turn {
      animation: none;
    }
  }
  @media (forced-colors: active) {
    .glyph {
      forced-color-adjust: none;
      border-color: CanvasText;
    }
    .needs-you,
    .asks,
    .ready {
      background: CanvasText;
    }
    .asks::after {
      color: Canvas;
    }
    .plan .track {
      stroke: GrayText;
    }
    .still svg {
      stroke: CanvasText;
    }
    .plan .arc,
    .plan .check path {
      stroke: CanvasText;
    }
  }
</style>
