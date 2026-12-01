<script lang="ts">
// "Next · 2 left" in the sheet's header (docs/specs/redesign-board.md, N4):
// the walk over the Needs you list, in a place apart from any decision
// button. When the walk has been everywhere: "Nothing else needs you.", in
// the same place, as plain text.
import { formatShortcut, inBrowserTab, isApple, liveKeys } from "../keys/shortcut";
import { useOvra } from "../shell/context";
import { needsWalk } from "./walk.svelte";

const { transport, workspace } = useOvra();
const walk = needsWalk(transport);
const keys = formatShortcut(liveKeys("Mod+J", inBrowserTab()), isApple());
</script>

{#if walk.left > 0}
  <button
    type="button"
    class="btn quiet"
    data-testid="needs-next"
    title="The next thing that needs you ({keys})"
    onclick={() => void walk.go(workspace)}><span>Next<span class="left">{` · ${walk.left} left`}</span></span></button
  >
{:else}
  <span class="done" data-testid="needs-next-done">Nothing else needs you.</span>
{/if}

<style>
  /* A sheet beside the board at 1100 px: the count gives way, so Hide board and Close stay in the header. */
  @container sheet-head (max-width: 760px) {
    .left {
      display: none;
    }
  }
  .done {
    display: inline-flex;
    align-items: center;
    height: var(--ctl);
    color: var(--text-2);
    font: var(--t-small);
    white-space: nowrap;
  }
</style>
