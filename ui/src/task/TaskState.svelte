<script lang="ts">
// The task's state in its sheet's header: the glyph and word its card shows,
// how long it waits or has worked, and the repositories it changes. The
// minute count moves on by itself, on the same clock as the cards.
import { clock, tickClock } from "../kit/clock.svelte";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD_GLYPH } from "../kit/status";
import { type HeaderInput, headerState, reposTag } from "./header";

let { info, repos }: { info: Omit<HeaderInput, "now">; repos: string[] } = $props();

$effect(tickClock);
const shown = $derived(headerState({ ...info, now: clock.now }));
const glyph = $derived(WORD_GLYPH[shown.word]);
const tag = $derived(reposTag(repos));
/** The word stays whole; how long it waits gives way in a narrow sheet. */
const word = $derived(shown.line.split(" · ")[0] ?? shown.line);
const time = $derived(shown.line.slice(word.length));
</script>

<span class="state" data-testid="task-state" title={shown.line}>
  <span class="word" data-word={shown.word}
    ><StatusGlyph kind={glyph.kind} still={glyph.still} /><span>{word}{#if time}<span class="time">{time}</span>{/if}</span></span
  >
  {#if tag}<span class="repos" title={repos.join(", ")}>{tag}</span>{/if}
</span>

<style>
  .state {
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
  /* A sheet beside the board: how long it waits gives way to the title (it is on the card and in the tooltip). */
  @container sheet-head (max-width: 900px) {
    .time {
      display: none;
    }
  }
  /* Warm only while the task waits for the person (P0-3 rule). */
  .word:is([data-word="wants-approval"], [data-word="asks-you"], [data-word="ready-for-review"], [data-word="check-failed"], [data-word="setup-failed"]) {
    color: var(--waits);
  }
</style>
