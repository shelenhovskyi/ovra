<script lang="ts">
// The header's "Parts · 2 of 3" while the rail is hidden (under 1440 with the
// board shown): the same parts in a popover, so they stay one press away.
import Popover from "../kit/Popover.svelte";
import Parts from "./Parts.svelte";
import { type PartRow, partsLabel } from "./rail";

let {
  parts,
  current,
  onpart,
}: { parts: PartRow[]; current: string | undefined; onpart: (part: string | undefined) => void } = $props();

let open = $state(false);
</script>

<span class="holder">
  <button type="button" class="btn quiet sm" aria-expanded={open} onclick={() => (open = !open)}
    ><span>Parts<span class="count">{partsLabel(parts).slice("Parts".length)}</span></span></button
  >
  {#if open}
    <div class="place">
      <Popover label="Parts" onclose={() => (open = false)}>
        <Parts
          {parts}
          {current}
          onpart={(part) => {
            open = false;
            onpart(part);
          }}
        />
      </Popover>
    </div>
  {/if}
</span>

<style>
  /* A sheet beside the board at 1100 px: the count gives way, so Hide board and Close stay in the header. */
  @container sheet-head (max-width: 760px) {
    .count {
      display: none;
    }
  }
  .holder {
    position: relative;
    display: inline-flex;
  }
  .place {
    position: absolute;
    top: 100%;
    right: 0;
    z-index: 3;
    width: min(280px, 80vw);
    margin-top: var(--sp-1);
  }
</style>
