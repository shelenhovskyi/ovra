<script lang="ts" module>
import type { TaskKind } from "../lib/protocol";
import { KINDS } from "./kinds";

// Parsed once per kind and cloned after that, as shell/Icon.svelte does.
const parsed = new Map<TaskKind, DocumentFragment>();

export function shapes(kind: TaskKind) {
  return (svg: SVGSVGElement) => {
    let shape = parsed.get(kind);
    if (!shape) {
      const holder = document.createElementNS("http://www.w3.org/2000/svg", "svg");
      holder.innerHTML = KINDS[kind].svg;
      shape = document.createDocumentFragment();
      shape.append(...holder.childNodes);
      parsed.set(kind, shape);
    }
    svg.replaceChildren(shape.cloneNode(true));
  };
}
</script>

<script lang="ts">
// A task's kind icon in the state's colour, in place of its status glyph
// (owner picked variant A, 2026-12-06): the mark in its corner says the
// state by shape too, so no state rests on colour alone. Done tasks are grey
// with no mark. Decorative: the row's tooltip and hidden word say the state.
import { arcShare, type Progress } from "../kit/progress";
import type { GlyphKind } from "../kit/status";

let {
  kind,
  state,
  still = false,
  enter = false,
  progress = null,
  explained = false,
}: {
  kind: TaskKind;
  state: GlyphKind;
  /** A working task that has not begun: its mark stands still, dashed. */
  still?: boolean;
  /** The state is new: the icon pops in (not under reduced motion). */
  enter?: boolean;
  /** How far the task's plan is: the mark's arc is as long as the share done, as in StatusGlyph. */
  progress?: Progress | null;
  /** Hover says what the kind means ("Bug: fixes something broken"). */
  explained?: boolean;
} = $props();

/** The mark's ring: radius 3 in its 8 px box. */
const RING = 2 * Math.PI * 3;
const drawn = $derived(state === "working" && !still && progress !== null && progress.total > 0 ? progress : null);
const arc = $derived(drawn === null ? null : `${(RING * arcShare(drawn)).toFixed(2)} ${RING.toFixed(2)}`);
</script>

<span class="kind {state}" class:still class:enter data-kind={kind} data-status={state} aria-hidden="true"
  title={explained ? `${KINDS[kind].name}: ${KINDS[kind].hint}` : undefined}
  ><svg class="icon" viewBox="0 0 24 24" focusable="false" {@attach shapes(kind)}></svg
  >{#if state === "working"}<svg class="mark" viewBox="0 0 8 8" focusable="false"
      ><circle class="track" cx="4" cy="4" r="3" />{#if arc}<circle
          class="arc"
          cx="4"
          cy="4"
          r="3"
          transform="rotate(-90 4 4)"
          stroke-dasharray={arc}
          data-progress="{drawn?.done}/{drawn?.total}"
        />{:else}<path class="arc" d="M4 1a3 3 0 0 1 3 3" />{/if}</svg
    >{:else if state === "needs-you" || state === "asks"}<svg class="mark" viewBox="0 0 8 8" focusable="false"
      ><circle class="dot" cx="4" cy="4" r="3.5" /></svg
    >{:else if state === "ready"}<svg class="mark" viewBox="0 0 8 8" focusable="false"
      ><circle class="dot" cx="4" cy="4" r="4" /><path class="check" d="M2.3 4.1 3.5 5.2 5.8 2.8" /></svg
    >{:else if state === "failed"}<svg class="mark" viewBox="0 0 8 8" focusable="false"
      ><path class="dot" d="M4 .3 7.8 7.4H.2Z" /><path class="bang" d="M4 3v2" /></svg
    >{:else if state === "stopped"}<svg class="mark" viewBox="0 0 8 8" focusable="false"
      ><rect class="dot" x="1.2" y="1.2" width="5.6" height="5.6" rx="1" /></svg
    >{/if}</span
>

<style>
  .kind {
    --c: var(--text-3);
    position: relative;
    display: inline-block;
    flex: none;
    width: 16px;
    height: 16px;
    color: var(--c);
  }
  .working,
  .ready {
    --c: var(--accent);
  }
  .working.still {
    --c: var(--text-3);
  }
  .needs-you,
  .asks {
    --c: var(--waits-fill);
  }
  .failed {
    --c: var(--danger);
  }
  .icon {
    display: block;
    width: 16px;
    height: 16px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.75;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  /* The mark sits on a disc of the row's own ground, cut into the icon's corner. */
  .mark {
    position: absolute;
    right: -5px;
    bottom: -5px;
    width: 10px;
    height: 10px;
    padding: 1px;
    border-radius: 50%;
    background: var(--mark-ground, var(--s1));
    box-sizing: border-box;
  }
  .dot {
    fill: var(--c);
  }
  .stopped .dot {
    fill: var(--text-3);
  }
  .check {
    fill: none;
    stroke: var(--accent-ink);
    stroke-width: 1.2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .bang {
    stroke: var(--mark-ground, var(--s1));
    stroke-width: 1;
    stroke-linecap: round;
  }
  .track,
  .arc {
    fill: none;
    stroke-width: 1.6;
  }
  .track {
    stroke: var(--accent-soft);
  }
  .arc {
    stroke: var(--accent);
    stroke-linecap: round;
    transition: stroke-dasharray var(--dur-3) var(--ease-out);
  }
  .working:not(.still) .mark {
    animation: spin 1.1s linear infinite;
  }
  /* Queued: the ring dashed and still, so it reads "not yet". */
  .still .track {
    stroke: var(--text-3);
    stroke-width: 1.4;
    stroke-dasharray: 1.6 1.4;
  }
  .still .arc {
    display: none;
  }
  .enter {
    animation: pop var(--dur-3) var(--ease-out);
  }
  @keyframes pop {
    from {
      opacity: 0;
      transform: scale(0.7);
    }
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .working .mark,
    .enter {
      animation: none;
    }
  }
  @media (forced-colors: active) {
    .kind {
      forced-color-adjust: none;
      --c: CanvasText;
      --accent: CanvasText;
      --accent-soft: Canvas;
      --accent-ink: Canvas;
      --text-3: CanvasText;
      --mark-ground: Canvas;
    }
  }
</style>
