<script lang="ts">
// The passage the next message answers (quote.ts), above the reply field:
// one line of it, and × to send the message without it.
import Icon from "../shell/Icon.svelte";

let { quote, oncancel }: { quote: string; oncancel: () => void } = $props();
</script>

<div class="quote" data-testid="reply-quote">
  <Icon name="reply" small />
  <span class="text" title={quote}>{quote}</span>
  <button type="button" class="btn quiet icon sm" aria-label="Don't reply to it" title="Don't reply to it" onclick={oncancel}
    ><Icon name="close" small /></button
  >
</div>

<style>
  .quote {
    flex-basis: 100%;
    order: -2;
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
    padding-left: var(--sp-2);
    font: var(--t-small);
    color: var(--text-2);
    background: var(--accent-soft);
    border-radius: var(--r-control);
  }
  .quote > :global(.icon) {
    color: var(--accent);
  }
  .text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
</style>
