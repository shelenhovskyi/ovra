<script lang="ts">
// When a message came or was sent, as Claude's own app says it ("17m ago"), the moment in full in
// its tooltip. It stands first in the message's actions capsule (MessageBar), shown with it on hover
// or focus (owner, 2026-12-11): under the message it needed room that the lines hung under a message
// (a task's line, what was decided) take, and kept it empty while it hid. `edited`: the person
// changed its words since. Its words are drawn, not text: the message's text, copy and find stay
// the message's own.
import { clock, tickClock } from "../kit/clock.svelte";
import { agoText, fullText } from "../kit/time";

let { at, edited = false }: { at: number; edited?: boolean } = $props();
$effect(tickClock);
</script>

<time
  class="sent-at"
  datetime={new Date(at).toISOString()}
  title={fullText(at)}
  data-find-skip
  data-copy-skip
  data-ago="{agoText(at, Math.max(clock.now, at))}{edited ? ' · edited' : ''}"
  data-testid="sent-at"
></time>

<style>
  .sent-at {
    padding: 0 var(--sp-2);
    font-size: var(--fs-ui-sm);
    color: var(--text-2);
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
    -webkit-user-select: none;
    user-select: none;
  }
  .sent-at::after {
    content: attr(data-ago);
  }
</style>
