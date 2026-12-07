<script lang="ts">
// A corner readout of the window's frame rate and slowest frame, while
// Settings > Extras > Frame rate is on (frame-rate.ts).
import { type FrameReading, watchFrames } from "./frame-rate";

let reading = $state<FrameReading | null>(null);

$effect(() => watchFrames(window, (next) => (reading = next)));
</script>

<div class="frame-rate" aria-hidden="true" data-testid="frame-rate">
  {reading ? `${reading.fps} fps · ${reading.slowest} ms` : "… fps"}
</div>

<style>
  .frame-rate {
    position: fixed;
    right: var(--sp-2);
    bottom: var(--sp-2);
    z-index: 100;
    padding: var(--sp-1) var(--sp-2);
    border-radius: var(--radius-sm);
    background: var(--s2);
    box-shadow: 0 0 0 1px var(--separator);
    color: var(--text-2);
    font-family: var(--mono);
    font-size: var(--fs-ui-sm);
    font-variant-numeric: tabular-nums;
    pointer-events: none;
    -webkit-user-select: none;
    user-select: none;
  }
</style>
