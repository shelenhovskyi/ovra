<script lang="ts">
// The task's state in its sheet's header: the glyph and word its card shows,
// and how long it waits or has worked (the repositories it changes are in
// More > Details). The minute count moves on by itself, on the same clock as the cards.
// While the footer acts on what waits (an approval, a question, the decision bar), the
// word is said there: the header keeps it for screen readers only, unless it waited an hour.
import { untrack } from "svelte";
import { announce } from "../kit/announce.svelte";
import { clock, tickClock } from "../kit/clock.svelte";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD_GLYPH } from "../kit/status";
import { type HeaderInput, headerState } from "./header";

let { info, said = false }: { info: Omit<HeaderInput, "now">; said?: boolean } = $props();

$effect(tickClock);
const shown = $derived(headerState({ ...info, now: clock.now }));
const glyph = $derived(WORD_GLYPH[shown.word]);
/** The word stays whole; how long it waits gives way in a narrow sheet. */
const word = $derived(shown.line.split(" · ")[0] ?? shown.line);
const time = $derived(shown.line.slice(word.length));
/**
 * The open task turning Ready for review or Failed is news the person waits
 * for: said once, as it happens (a toast steps aside for the open task).
 */
let was = untrack(() => shown.word);
$effect(() => {
  const now = shown.word;
  if (now === was) return;
  was = now;
  if (now === "ready-for-review" || now === "failed") untrack(() => announce(`${word}.`));
});
</script>

<span class="state" class:visually-hidden={said && !time} data-testid="task-state" title={shown.line}>
  <span class="word" data-word={shown.word}
    ><StatusGlyph kind={glyph.kind} still={glyph.still} /><span class="words">{word}{#if time}<span class="time">{time}</span>{/if}</span></span
  >
</span>

<style>
  .state {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: var(--sp-3);
    font: var(--t-small);
    color: var(--text-2);
    white-space: nowrap;
  }
  .word {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-2);
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }
  .time {
    white-space: pre;
  }
  /* A narrower centre: how long it waits gives way to the title (it is in the tooltip). */
  @container centre (max-width: 900px) {
    .time {
      display: none;
    }
  }
  /* A narrow centre (a laptop with the side open): the glyph alone, its word
     in the tooltip and still read out; the title keeps the room. */
  @container centre (max-width: 720px) {
    .words {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
    }
  }
  /* Warm only while the task waits for the person (P0-3 rule). */
  .word:is(
      [data-word="wants-approval"],
      [data-word="asks-you"],
      [data-word="check-failed"],
      [data-word="setup-failed"],
      [data-word="failed"]
    ) {
    color: var(--waits);
  }
  /* Ready is good news: the accent, as its glyph in the list. */
  .word[data-word="ready-for-review"] {
    color: var(--accent);
  }
</style>
