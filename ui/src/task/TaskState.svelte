<script lang="ts">
// The task's state in its sheet's header: the glyph and word its card shows,
// how long it waits or has worked, and the repositories it changes. The
// minute count moves on by itself.
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD_GLYPH } from "../kit/status";
import { type HeaderInput, headerState, reposTag } from "./header";

let { info, repos }: { info: Omit<HeaderInput, "now">; repos: string[] } = $props();

let now = $state(Date.now());
$effect(() => {
  const timer = setInterval(() => (now = Date.now()), 30_000);
  return () => clearInterval(timer);
});
const shown = $derived(headerState({ ...info, now }));
const glyph = $derived(WORD_GLYPH[shown.word]);
const tag = $derived(reposTag(repos));
</script>

<span class="state" data-testid="task-state">
  <span class="word" data-word={shown.word}><StatusGlyph kind={glyph.kind} still={glyph.still} />{shown.line}</span>
  {#if tag}<span class="repos" title={repos.join(", ")}>{tag}</span>{/if}
</span>

<style>
  .state {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-3);
    min-width: 0;
    font: var(--t-small);
    color: var(--text-2);
    white-space: nowrap;
  }
  .word {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-2);
    font-variant-numeric: tabular-nums;
  }
  /* Warm only while the task waits for the person (P0-3 rule). */
  .word:is([data-word="wants-approval"], [data-word="asks-you"], [data-word="ready-for-review"], [data-word="check-failed"]) {
    color: var(--waits);
  }
</style>
