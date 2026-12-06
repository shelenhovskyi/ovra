<script lang="ts">
// One of the status glyphs (./status.ts). Decorative: the word beside
// it says the state, so it is never told by colour or shape alone.
import type { GlyphKind } from "./status";

let {
  kind,
  still = false,
  enter = false,
}: {
  kind: GlyphKind;
  still?: boolean;
  /** The state is new: a ready or done glyph pops in and its check draws (not under reduced motion). */
  enter?: boolean;
} = $props();

/** One turn of the working ring, as in the style below. */
const SPIN_MS = 1100;
/**
 * Every working ring turns in step with the clock: one drawn again (its
 * line re-rendered, its state back to working) goes on where it would be,
 * not from the top with a jump (owner, 2026-12-06: the ring jerked).
 */
const phase = `-${Date.now() % SPIN_MS}ms`;
</script>

<span
  class="glyph {kind}"
  class:still
  class:enter
  data-status={kind}
  aria-hidden="true"
  style:animation-delay={kind === "working" && !still ? phase : undefined}
></span>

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
  /* Queued: the same ring, dashed and still, so it reads "not yet". */
  .working.still {
    border: 2px dashed var(--text-3);
    animation: none;
  }
  .needs-you,
  .asks {
    background: var(--waits-fill);
    box-shadow: 0 0 0 3px var(--warn-soft);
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
    .working {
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
  }
</style>
