<script lang="ts">
// Ticks on the right edge of a long conversation (scroll-marks.ts) for the
// rows marked `data-mark`: the person's messages, what waits for them,
// errors. A press scrolls there. Hidden from screen readers: find and Jump
// serve them. Places are read when the conversation or its box changes
// size, never while it scrolls. `fixed`: the conversation scrolls in a box
// this cannot sit in (the Coordinator's centre), so it lies over that box.
import { scrolledFromTop, scrollFromTop } from "./end-box";
import { isMarkKind, type Mark, marksOf, sameMarks } from "./scroll-marks";

let {
  scroller,
  content,
  fixed = false,
  onjump,
}: {
  scroller: HTMLElement | null | undefined;
  /** What grows as the conversation does; its rows carry `data-mark`. */
  content: HTMLElement | null | undefined;
  fixed?: boolean;
  /** Before a press scrolls: stop following the end. */
  onjump?: () => void;
} = $props();

const NAME = { mine: "Your message", waits: "Waits for you", error: "Error" } as const;
/** Room left above a row scrolled to. */
const ROOM_PX = 16;

let marks = $state.raw<Mark[]>([]);
let place = $state.raw<{ top: number; left: number; height: number } | null>(null);

function measure(box: HTMLElement, rows: HTMLElement): void {
  const view = box.clientHeight;
  let next: Mark[] = [];
  if (box.scrollHeight > 0 && view > 0) {
    const rect = box.getBoundingClientRect();
    if (fixed) {
      const at = { top: rect.top, left: rect.right, height: view };
      if (place?.top !== at.top || place.left !== at.left || place.height !== at.height) place = at;
    }
    const base = rect.top - scrolledFromTop(box);
    const found = [...rows.querySelectorAll<HTMLElement>("[data-mark]")].flatMap((el) => {
      const kind = el.dataset.mark;
      const box = el.getBoundingClientRect();
      // Not drawn (a place for what waits, with nothing waiting): no mark.
      return isMarkKind(kind) && box.height > 0 ? [{ kind, top: box.top - base }] : [];
    });
    next = marksOf(found, box.scrollHeight, view);
  }
  if (!sameMarks(marks, next)) marks = next;
}

$effect(() => {
  const [box, rows] = [scroller, content];
  if (!box || !rows || typeof ResizeObserver === "undefined") return;
  const observer = new ResizeObserver(() => measure(box, rows));
  observer.observe(box);
  observer.observe(rows);
  const onresize = () => measure(box, rows);
  if (fixed) window.addEventListener("resize", onresize);
  return () => {
    observer.disconnect();
    window.removeEventListener("resize", onresize);
  };
});

function jump(mark: Mark): void {
  if (!scroller) return;
  onjump?.();
  scrollFromTop(scroller, mark.top - ROOM_PX);
}
</script>

{#if marks.length > 0 && (!fixed || place)}
  <div
    class="marks"
    class:fixed
    aria-hidden="true"
    data-testid="scroll-marks"
    style:top={place && fixed ? `${place.top}px` : null}
    style:left={place && fixed ? `${place.left}px` : null}
    style:height={place && fixed ? `${place.height}px` : null}
  >
    {#each marks as mark (mark.top)}
      <button
        type="button"
        tabindex="-1"
        class="tick {mark.kind}"
        title={NAME[mark.kind]}
        style:top="calc({mark.at} * (100% - 4px))"
        onclick={() => jump(mark)}
      ></button>
    {/each}
  </div>
{/if}

<style>
  /* Beside the scroll bar, not over it: narrow enough to leave the text alone. */
  .marks {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    width: 10px;
    z-index: 2;
    pointer-events: none;
  }
  .marks.fixed {
    position: fixed;
    bottom: auto;
    transform: translateX(-100%);
  }
  .tick {
    all: unset;
    position: absolute;
    right: 1px;
    width: 8px;
    height: 4px;
    border-radius: 1px;
    cursor: pointer;
    pointer-events: auto;
    background: var(--text-3);
  }
  .tick.waits {
    background: var(--waits);
  }
  .tick.error {
    background: var(--danger);
  }
  .tick:hover {
    outline: 1px solid var(--text);
  }
  @media (forced-colors: active) {
    .tick {
      background: CanvasText;
    }
  }
</style>
