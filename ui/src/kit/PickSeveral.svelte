<script lang="ts">
// A question that takes several of its options (board `Choices.multiple`):
// one checkbox row per option and one Answer button, which sends the picked
// options joined by `PICKED_SEPARATOR` (owner, 2026-12-08). The suggested
// option starts ticked, so one press answers as a single pick would.
import type { Snippet } from "svelte";
import { PICKED_SEPARATOR } from "../lib/protocol/board";

let {
  options,
  recommended,
  reason,
  disabled = false,
  small = false,
  label,
  more,
  onanswer,
}: {
  options: string[];
  recommended?: number | null;
  /** Why the suggested option is suggested: its tooltip. */
  reason?: string | null;
  disabled?: boolean;
  /** Small buttons, as on a card in the conversation. */
  small?: boolean;
  /** The group's name for screen readers: the question. */
  label: string;
  /** Buttons before Answer, such as "Other". */
  more?: Snippet;
  onanswer: (text: string) => void;
} = $props();

// Seeded once from the suggestion; the person's ticks are theirs after that.
// svelte-ignore state_referenced_locally
let ticked = $state<boolean[]>(options.map((_, i) => i === recommended));
const picked = $derived(options.filter((_, i) => ticked[i]));
</script>

<fieldset class="several" class:small data-testid="pick-several">
  <legend class="visually-hidden">{label}</legend>
  {#each options as option, i (i)}
    <label class="row" title={recommended === i ? (reason ?? undefined) : undefined}>
      <input type="checkbox" bind:checked={ticked[i]} {disabled} />
      <span class="text">{option}</span>
      {#if recommended === i}<span class="suggested">Suggested</span>{/if}
    </label>
  {/each}
  <span class="buttons">
    {@render more?.()}
    <button
      type="button"
      class="btn primary"
      class:sm={small}
      data-testid="pick-several-answer"
      disabled={disabled || picked.length === 0}
      onclick={() => onanswer(picked.join(PICKED_SEPARATOR))}>Answer</button
    >
  </span>
</fieldset>

<style>
  .several {
    margin: 0;
    padding: 0;
    border: 0;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
  }
  .row {
    display: flex;
    align-items: baseline;
    gap: var(--sp-2);
    padding: var(--sp-1) 0;
    cursor: pointer;
  }
  /* Full-size rows (the phone): a fingertip's height each. */
  .several:not(.small) .row {
    min-height: 44px;
    align-items: center;
  }
  .row input {
    flex: none;
    margin: 0;
    accent-color: var(--accent);
  }
  .text {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .suggested {
    flex: none;
    color: var(--text-2);
    font-size: var(--fs-ui-sm);
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: var(--btn-gap);
    margin-top: var(--sp-1);
  }
</style>
