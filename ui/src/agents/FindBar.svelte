<script lang="ts">
// The find bar over a conversation (Mod+F): at the top right of the reading
// column, like the terminal's. Typing counts the matches and goes to the
// first; Enter goes to the next, Shift+Enter to the previous, Escape closes
// it and gives the focus back to where it was.
import { tick } from "svelte";
import Icon from "../shell/Icon.svelte";
import type { ConversationFind } from "./find.svelte";

let { find, label = "Find in conversation" }: { find: ConversationFind; label?: string } = $props();

let input = $state<HTMLInputElement>();
/** Where the focus was when the bar opened: Escape takes it back there. */
let before: HTMLElement | null = null;

$effect(() => {
  void find.focusAsk;
  if (!find.open) return;
  const at = document.activeElement;
  if (at instanceof HTMLElement && at !== input && at !== document.body) before = at;
  void tick().then(() => {
    input?.focus();
    input?.select();
  });
});

function close(): void {
  find.close();
  const back = before;
  before = null;
  if (back?.isConnected) back.focus({ preventScroll: true });
}

function onkeydown(event: KeyboardEvent): void {
  if (event.key === "Enter") {
    event.preventDefault();
    find.step(event.shiftKey ? -1 : 1);
  } else if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    close();
  }
}
</script>

{#if find.open}
  <div class="find" role="search" aria-label={label} data-find-skip data-testid="conversation-find">
    <Icon name="search" small />
    <input
      type="text"
      placeholder="Find"
      aria-label={label}
      spellcheck="false"
      autocomplete="off"
      bind:this={input}
      value={find.query}
      oninput={(event) => find.setQuery(event.currentTarget.value)}
      {onkeydown}
    />
    <span class="count" aria-live="polite" data-testid="conversation-find-count">{find.label}</span>
    <button
      type="button"
      class="previous"
      aria-label="Previous match"
      title="Previous match (Shift+Enter)"
      disabled={find.count === 0}
      onclick={() => find.step(-1)}><Icon name="chevron" small /></button
    >
    <button type="button" aria-label="Next match" title="Next match (Enter)" disabled={find.count === 0} onclick={() => find.step(1)}
      ><Icon name="chevron" small /></button
    >
    <button type="button" aria-label="Close find" title="Close (Escape)" onclick={close}><Icon name="close" small /></button>
  </div>
{/if}

<style>
  .find {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
    padding: var(--sp-1) var(--sp-1) var(--sp-1) var(--sp-2);
    color: var(--text-2);
    background: var(--s2);
    border-radius: var(--r-control);
    /* A hairline and a soft lift: it floats over the conversation. */
    box-shadow:
      0 0 0 1px var(--s3),
      0 4px 12px rgba(0, 0, 0, 0.16);
  }
  input {
    width: 200px;
    min-width: 0;
    height: var(--ctl-sm);
    padding: 0 var(--sp-2);
    font: inherit;
    font-size: var(--fs-ui);
    color: var(--text);
    background: transparent;
    border: none;
    border-radius: var(--r-control);
  }
  input:focus-visible {
    outline: 1px solid var(--accent);
  }
  .count {
    padding-inline: var(--sp-1);
    font-size: var(--fs-ui-sm);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .count:empty {
    display: none;
  }
  button {
    display: grid;
    place-items: center;
    width: var(--ctl-sm);
    height: var(--ctl-sm);
    padding: 0;
    color: inherit;
    background: none;
    border: none;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  button:hover:not(:disabled) {
    color: var(--text);
    background: var(--s4);
  }
  button:disabled {
    opacity: 0.4;
    cursor: default;
  }
  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .previous :global(svg) {
    transform: rotate(180deg);
  }
  @media (forced-colors: active) {
    .find {
      border: 1px solid CanvasText;
    }
  }
</style>
