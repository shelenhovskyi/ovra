<script lang="ts">
// A quote pill's words, opened by a press on the pill (quotes.svelte.ts):
// who said it and what, to change; or the words back into the text as the
// person's own.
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
  onunquote: () => void;
  onclose: () => void;
} = $props();

// The popover edits its own copy; the box changes only on Done.
// svelte-ignore state_referenced_locally
let from = $state(quote.from ?? "");
// svelte-ignore state_referenced_locally
let text = $state(quote.text);
</script>

<div class="quote-edit" style:left="{Math.max(8, Math.min(left, window.innerWidth - 448))}px" style:bottom="{bottom}px">
  <Popover label="Quote" {onclose}>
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
        <textarea class="field" bind:value={text} rows="8" autocorrect="off"></textarea>
      </label>
      <div class="row">
        <button type="button" class="btn quiet" title="Send these words as yours, not as a quote" onclick={onunquote}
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
    width: min(440px, calc(100vw - 16px));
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
    max-height: 50vh;
  }
  .row {
    display: flex;
    justify-content: flex-end;
    gap: var(--btn-gap);
  }
</style>
