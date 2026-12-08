<script lang="ts">
// The one find bar (Mod+F) over a conversation or a terminal: a search
// glyph, the words, how many matches, previous, next and close. Enter goes
// to the next match, Shift+Enter to the previous, Escape closes it. What
// finds and counts is the caller's; this only looks and acts the same.
import Icon from "../shell/Icon.svelte";

let {
  label,
  value,
  count,
  canStep,
  onquery,
  onstep,
  onclose,
  testid,
  countTestid,
}: {
  label: string;
  value: string;
  /** "3 of 12", "No results", or "" with nothing typed. */
  count: string;
  /** Whether there is a match to go to. */
  canStep: boolean;
  onquery: (value: string) => void;
  onstep: (by: 1 | -1) => void;
  onclose: () => void;
  testid?: string;
  countTestid?: string;
} = $props();

let input = $state<HTMLInputElement>();

/** Focuses the words with them selected. */
export function focus(): void {
  input?.focus();
  input?.select();
}

function onkeydown(event: KeyboardEvent): void {
  if (event.key === "Enter") {
    event.preventDefault();
    onstep(event.shiftKey ? -1 : 1);
  } else if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    onclose();
  }
}
</script>

<div class="find" role="search" aria-label={label} data-find-skip data-testid={testid}>
  <Icon name="search" small />
  <input
    class="bare"
    type="text"
    placeholder="Find"
    aria-label={label}
    spellcheck="false" autocorrect="off"
    autocomplete="off"
    bind:this={input}
    {value}
    oninput={(event) => onquery(event.currentTarget.value)}
    {onkeydown}
  />
  <span class="count" aria-live="polite" data-testid={countTestid}>{count}</span>
  <button
    type="button"
    class="previous"
    aria-label="Previous match"
    title="Previous match (Shift+Enter)"
    disabled={!canStep}
    onclick={() => onstep(-1)}><Icon name="chevron" small /></button
  >
  <button type="button" aria-label="Next match" title="Next match (Enter)" disabled={!canStep} onclick={() => onstep(1)}
    ><Icon name="chevron" small /></button
  >
  <button type="button" aria-label="Close find" title="Close (Escape)" onclick={onclose}><Icon name="close" small /></button>
</div>

<style>
  .find {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
    padding: var(--sp-1) var(--sp-1) var(--sp-1) var(--sp-2);
    color: var(--text-2);
    background: var(--s2);
    border-radius: var(--r-control);
    /* A hairline and a soft lift: it floats over what it finds in, as popovers do. */
    box-shadow: var(--card-shadow);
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
