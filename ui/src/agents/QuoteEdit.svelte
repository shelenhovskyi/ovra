<script lang="ts">
// A quote pill's words, opened by a press on the pill (quotes.svelte.ts):
// who said it and what, to change; or the words back into the text as the
// person's own. Every way out keeps what the person typed here.
import Popover from "../kit/Popover.svelte";
import type { Quote } from "./quotes.svelte";

let {
  quote,
  left,
  bottom,
  onsave,
  onunquote,
  onclose,
}: {
  quote: Quote;
  left: number;
  bottom: number;
  onsave: (next: { from: string | null; text: string }) => void;
  onunquote: (text: string) => void;
  onclose: () => void;
} = $props();

// The popover edits its own copy; the box takes it on Done, on Make it my
// text and on any other way the popover closes (Escape, a press outside).
// svelte-ignore state_referenced_locally
let from = $state(quote.from ?? "");
// svelte-ignore state_referenced_locally
let text = $state(quote.text);
// All the words at once when they fit: a line a row, up to the height above the pill.
// svelte-ignore state_referenced_locally
const rows = Math.min(Math.max(quote.text.split("\n").length, 8), 40);
/** The words open from their first line, with the caret there. */
/** Saves changed words as it closes, so they are there the next time it opens. */
function close(): void {
  const next = { from: from.trim() || null, text: text.trim() };
  if (next.text && (next.text !== quote.text || next.from !== (quote.from ?? null))) onsave(next);
  else onclose();
}
function fromTop(node: HTMLTextAreaElement): void {
  requestAnimationFrame(() => {
    node.setSelectionRange(0, 0);
    node.scrollTop = 0;
  });
}
</script>

<div
  class="quote-edit"
  style:left="{Math.max(8, Math.min(left, window.innerWidth - 568))}px"
  style:bottom="{bottom}px"
  style:--edit-bottom="{bottom}px"
>
  <Popover label="Quote" onclose={close}>
    <form
      class="body"
      onsubmit={(event) => {
        event.preventDefault();
        if (text.trim()) onsave({ from: from.trim() || null, text: text.trim() });
      }}
    >
      <label>
        <span>From</span>
        <input class="field" bind:value={from} placeholder="Who said it" autocorrect="off" spellcheck="false" />
      </label>
      <label>
        <span>Words</span>
        <textarea class="field" bind:value={text} {rows} autocorrect="off" {@attach fromTop}></textarea>
      </label>
      <div class="row">
        <button type="button" class="btn quiet" title="Send these words as yours, not as a quote" onclick={() => onunquote(text.trim())}
          >Make it my text</button
        >
        <button type="submit" class="btn primary" disabled={!text.trim()}>Done</button>
      </div>
    </form>
  </Popover>
</div>

<style>
  .quote-edit {
    position: fixed;
    z-index: 22;
    width: min(560px, calc(100vw - 16px));
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
    padding: var(--sp-1);
  }
  label {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
  }
  label span {
    font: var(--t-caption);
    color: var(--text-2);
  }
  textarea {
    resize: vertical;
    /* The form's other rows take about 140px. */
    max-height: calc(100vh - var(--edit-bottom) - 160px);
  }
  .row {
    display: flex;
    justify-content: flex-end;
    gap: var(--btn-gap);
  }
</style>
