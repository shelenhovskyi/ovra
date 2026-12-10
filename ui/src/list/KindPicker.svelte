<script lang="ts">
// "Change icon" from a task row's menu: every kind's icon in a grid under the
// row, the task's own pressed. A press sets it for good (`agents.set_kind`):
// the agent that names tasks no longer picks it. Arrow keys move in the grid.
import Popover from "../kit/Popover.svelte";
import type { TaskKind } from "../lib/protocol";
import KindIcon from "./KindIcon.svelte";
import { KINDS } from "./kinds";

let {
  top,
  left,
  current,
  onpick,
  onclose,
}: {
  /** Where it opens, in window pixels: under the row, at its start. */
  top: number;
  left: number;
  current: TaskKind | undefined;
  onpick: (kind: TaskKind) => void;
  onclose: () => void;
} = $props();

const ALL = Object.keys(KINDS) as TaskKind[];
const COLUMNS = 8;
const STEP: Partial<Record<string, number>> = {
  ArrowLeft: -1,
  ArrowRight: 1,
  ArrowUp: -COLUMNS,
  ArrowDown: COLUMNS,
};

function move(event: KeyboardEvent): void {
  const step = STEP[event.code];
  const at = event.target instanceof HTMLElement ? Number(event.target.dataset.at) : NaN;
  if (step === undefined || Number.isNaN(at)) return;
  event.preventDefault();
  const to = Math.min(ALL.length - 1, Math.max(0, at + step));
  (event.currentTarget as HTMLElement).querySelector<HTMLElement>(`[data-at="${to}"]`)?.focus();
}
</script>

<div class="place" style:top="{top}px" style:left="{left}px">
  <Popover label="Change icon" {onclose}>
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div class="grid" role="group" aria-label="Icons" onkeydown={move}>
      {#each ALL as kind, at (kind)}
        <button
          type="button"
          class="pick"
          data-at={at}
          aria-label={KINDS[kind].name}
          aria-pressed={kind === current}
          title="{KINDS[kind].name}: {KINDS[kind].hint}"
          onclick={() => onpick(kind)}><KindIcon {kind} state="done" /></button
        >
      {/each}
    </div>
  </Popover>
</div>

<style>
  .place {
    position: fixed;
    z-index: 20;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(8, 32px);
    gap: var(--sp-1);
  }
  .pick {
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    padding: 0;
    color: var(--text);
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
    --mark-ground: transparent;
  }
  /* The icons take the text's colour here, not a state's. */
  .pick :global(.kind) {
    --c: var(--text-2);
  }
  .pick:hover {
    background: var(--s3);
  }
  .pick:hover :global(.kind),
  .pick[aria-pressed="true"] :global(.kind) {
    --c: var(--text);
  }
  .pick[aria-pressed="true"] {
    background: var(--sel);
    box-shadow: inset 0 0 0 1px var(--accent);
  }
</style>
