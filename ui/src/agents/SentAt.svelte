<script lang="ts">
// When a message came or was sent, as Claude's own app says it ("17m ago"), the moment in full in
// its tooltip. Under the message while it is hovered or has focus, in the room between messages
// (Transcript, Coordinator page): it takes none of its own. `end`: under a bubble on the right;
// `edited`: the person changed its words since.
// Its words are drawn, not text: the message's text, copy and find stay the message's own.
import { clock, tickClock } from "../kit/clock.svelte";
import { agoText, fullText } from "../kit/time";

let { at, end = false, edited = false }: { at: number; end?: boolean; edited?: boolean } = $props();
$effect(tickClock);
</script>

<time
  class="sent-at"
  class:end
  datetime={new Date(at).toISOString()}
  title={fullText(at)}
  data-find-skip
  data-copy-skip
  data-ago="{agoText(at, Math.max(clock.now, at))}{edited ? ' · edited' : ''}"
  data-testid="sent-at"
></time>

<style>
  .sent-at {
    position: absolute;
    top: calc(100% + var(--sp-1));
    left: 0;
    font-size: var(--fs-ui-sm);
    line-height: var(--sp-4);
    color: var(--text-2);
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
    -webkit-user-select: none;
    user-select: none;
    opacity: 0;
    pointer-events: none;
  }
  .sent-at::after {
    content: attr(data-ago);
  }
  .end {
    left: auto;
    right: 0;
  }
  :global(:hover) > .sent-at,
  :global(:focus-within) > .sent-at {
    opacity: 1;
    pointer-events: auto;
  }
</style>
