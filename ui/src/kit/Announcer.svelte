<script lang="ts">
// The window's one live region: it reads out what `announce` is given. Out
// of sight, and never covered by a popover (see Popover.svelte).
import { announced } from "./announce.svelte";
</script>

<div class="announcer" aria-live="polite">
  {#key announced.count}<span>{announced.text}</span>{/key}
</div>

<style>
  .announcer {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
