<script lang="ts">
// A check row's output, under a check that did not pass: the lines that
// name what failed and the end of the log, the whole log one press away,
// and Copy for all of it. The output is the program's text: plain, never
// markup. A row with no output shows nothing more: its words say why.
import { untrack } from "svelte";
import { announce } from "../kit/announce.svelte";
import { cutShort, outputLines } from "./check-output";
import type { OpenReview } from "./open-review.svelte";
import type { CheckOutput } from "./summary";

let { review, output }: { review: OpenReview; output: CheckOutput } = $props();

let lines = $state<string[] | null>(null);
let all = $state(false);
let copied = $state(false);

/** The summary is built again on each new message: the output loads again only when it is another one. */
const key = $derived("item" in output ? `item:${output.item}` : `text:${output.text}`);

$effect(() => {
  void key;
  const from = untrack(() => output);
  let live = true;
  void review.checkOutput(from).then((got) => {
    if (live) lines = got;
  });
  return () => {
    live = false;
  };
});

const shown = $derived(lines === null ? [] : all ? lines : outputLines(lines));
const more = $derived(lines !== null && cutShort(lines));

let timer: ReturnType<typeof setTimeout> | undefined;
$effect(() => () => clearTimeout(timer));

async function copy(): Promise<void> {
  if (!lines) return;
  try {
    await navigator.clipboard.writeText(lines.join("\n"));
  } catch {
    return;
  }
  copied = true;
  announce("Copied");
  clearTimeout(timer);
  timer = setTimeout(() => (copied = false), 1500);
}
</script>

{#if lines !== null && lines.length > 0}
  <div class="check-output" data-testid="check-output">
    <pre aria-label="Output">{shown.join("\n")}</pre>
    <div class="acts">
      {#if more}<button type="button" class="btn sm" onclick={() => (all = !all)}>{all ? "Show less" : "Show all"}</button>{/if}
      <button type="button" class="btn sm" onclick={() => void copy()}>{copied ? "Copied" : "Copy"}</button>
    </div>
  </div>
{/if}

<style>
  .check-output {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    min-width: 0;
    margin-top: var(--sp-1);
  }
  pre {
    max-height: 320px;
    margin: 0;
    padding: var(--sp-2) var(--sp-3);
    overflow: auto;
    border-radius: var(--r-sm);
    background: var(--s2);
    color: var(--text);
    font: 0.75rem / 1.125rem var(--mono);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .acts {
    display: flex;
    gap: var(--btn-gap);
  }
</style>
