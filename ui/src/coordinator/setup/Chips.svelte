<script lang="ts" generics="T extends string">
// One choice of the setup page as a row of chips (a radio group): one stop in
// the tab order, arrow keys move the pick, the picked one's line under it.
import { tick } from "svelte";
import type { Choice } from "./words";

let {
  label,
  choices,
  value,
  onpick,
  line = true,
  testid,
}: {
  label: string;
  choices: readonly Choice<T>[];
  /** null: none of them (a number of the person's own, Custom). */
  value: T | null;
  onpick: (value: T) => void;
  /** Shows the picked one's line under the chips. */
  line?: boolean;
  testid?: string;
} = $props();

const picked = $derived(choices.find(([v]) => v === value));

function key(event: KeyboardEvent): void {
  const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[event.code];
  if (step === undefined) return;
  event.preventDefault();
  const at = choices.findIndex(([v]) => v === value);
  const next = choices[(at + step + choices.length) % choices.length];
  if (!next) return;
  onpick(next[0]);
  const group = event.currentTarget as HTMLElement;
  void tick().then(() => group.querySelector<HTMLElement>('[aria-checked="true"]')?.focus());
}
</script>

<!-- svelte-ignore a11y_interactive_supports_focus -->
<div class="chips" role="radiogroup" aria-label={label} data-testid={testid} onkeydown={key}>
  {#each choices as [v, name, tip], i (v)}
    <button
      type="button"
      role="radio"
      class="btn quiet sm"
      aria-checked={v === value}
      tabindex={v === value || (picked === undefined && i === 0) ? 0 : -1}
      title={tip}
      onclick={() => onpick(v)}>{name}</button
    >
  {/each}
</div>
{#if line && picked}<p class="line">{picked[2]}</p>{/if}

<style>
  /* The position in use reads as picked, the others stay quiet. */
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-1);
  }
  .chips > :global(:is(.btn, #kit)[aria-checked="true"]) {
    background: var(--sel);
    color: var(--text);
    box-shadow: inset 0 0 0 1px var(--ctl-edge);
  }
  .line {
    margin: var(--sp-1) 0 0;
    font: var(--t-small);
    color: var(--text-2);
  }
</style>
