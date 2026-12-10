<script lang="ts">
// A question's options as one compact list (owner, 2026-12-10, variant A, like
// Claude's own cards): a letter, the option in the person's words, its
// consequence on one quiet line under it, and a tick on the suggested one. A
// press answers at once: no Send, the answered line has Change. "Other
// answer" closes the list and opens the field for the person's own words.
import Icon from "../shell/Icon.svelte";

let {
  options,
  consequences = [],
  recommended = null,
  label,
  disabled = false,
  other = true,
  onpick,
  onother = () => {},
}: {
  options: readonly string[];
  /** One line per option, in its order: what picking it leads to. */
  consequences?: readonly (string | undefined)[];
  recommended?: number | null;
  /** The group's name for screen readers: the question. */
  label: string;
  disabled?: boolean;
  /** Whether the list ends with "Other answer". */
  other?: boolean;
  onpick: (option: number) => void;
  onother?: () => void;
} = $props();

const LETTERS = "ABCD";
</script>

<div class="choices" role="group" aria-label={label} data-testid="choices">
  {#each options as option, i (i)}
    <button type="button" class="choice" data-choice={i} {disabled} onclick={() => onpick(i)}>
      <span class="k" aria-hidden="true">{LETTERS[i] ?? i + 1}</span>
      <span class="l"
        >{option}{#if consequences[i]}{" "}<span class="c">{consequences[i]}</span>{/if}</span
      >
      {#if recommended === i}<span class="tick"><Icon name="check" small /><span class="visually-hidden">Suggested</span></span
        >{/if}
    </button>
  {/each}
  {#if other}
    <button type="button" class="choice own" data-testid="choices-other" {disabled} onclick={onother}>
      <span class="k" aria-hidden="true"><Icon name="reply" small /></span>
      <span class="l">Other answer</span>
    </button>
  {/if}
</div>

<style>
  .choices {
    display: flex;
    flex-direction: column;
    max-width: 100%;
    padding: var(--sp-1);
    background: var(--s2);
    border: 1px solid var(--separator);
    border-radius: var(--r-md);
  }
  .choice {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    gap: var(--sp-3);
    align-items: center;
    min-height: var(--ctl);
    padding: var(--sp-1) var(--sp-2);
    color: var(--text);
    font: var(--t-body);
    text-align: start;
    background: none;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  .choice:hover:not(:disabled) {
    background: var(--s3);
  }
  .choice:disabled {
    cursor: default;
    opacity: 0.6;
  }
  .k {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    color: var(--text-2);
    font: var(--t-small);
    background: var(--s3);
    border-radius: var(--r-xs);
  }
  .choice:hover .k {
    background: var(--s4);
  }
  .l {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .c {
    display: block;
    color: var(--text-2);
    font: var(--t-small);
  }
  .own .l {
    color: var(--text-2);
  }
  .tick {
    display: inline-flex;
    color: var(--accent);
  }
</style>
