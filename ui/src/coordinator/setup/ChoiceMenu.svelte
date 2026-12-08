<script lang="ts" generics="T extends string">
// One choice of the setup page as a button that opens a short menu under it:
// each item its name and one line, a check on the picked one (variant A of
// the friendlier set-up, 2026-12-08). The button reads the picked name.
import Popover from "../../kit/Popover.svelte";
import Icon from "../../shell/Icon.svelte";
import type { Choice } from "./words";

const {
  label,
  choices,
  value,
  onpick,
  testid,
}: {
  label: string;
  choices: readonly Choice<T>[];
  value: T;
  onpick: (value: T) => void;
  testid?: string;
} = $props();

let open = $state(false);
const picked = $derived(choices.find(([v]) => v === value));

function pick(v: T): void {
  open = false;
  if (v !== value) onpick(v);
}

function focusPicked(node: HTMLElement): void {
  node.querySelector<HTMLElement>('[aria-checked="true"]')?.focus();
}
</script>

<span class="place">
  <button
    type="button"
    class="btn sm"
    aria-haspopup="menu"
    aria-expanded={open}
    aria-label="{label}: {picked?.[1] ?? value}"
    data-testid={testid}
    onclick={() => (open = !open)}>{picked?.[1] ?? value}<Icon name="chevron" small /></button
  >
  {#if open}
    <span class="menu">
      <Popover {label} onclose={() => (open = false)}>
        <div role="menu" aria-label={label} {@attach focusPicked}>
          {#each choices as [v, name, line] (v)}
            <button type="button" role="menuitemradio" aria-checked={v === value} onclick={() => pick(v)}>
              <span class="check" aria-hidden="true">{#if v === value}<Icon name="check" small />{/if}</span>
              <span class="text"><span>{name}</span><span class="line">{line}</span></span>
            </button>
          {/each}
        </div>
      </Popover>
    </span>
  {/if}
</span>

<style>
  .place {
    position: relative;
    display: inline-flex;
  }
  .menu {
    position: absolute;
    top: 100%;
    right: 0;
    z-index: 3;
    width: min(320px, 80vw);
    margin-top: var(--sp-1);
  }
  [role="menu"] {
    display: flex;
    flex-direction: column;
  }
  [role="menuitemradio"] {
    display: flex;
    gap: var(--sp-2);
    align-items: flex-start;
    padding: var(--sp-2);
    font: var(--t-body);
    color: var(--text);
    text-align: left;
    background: none;
    border: 0;
    border-radius: var(--r-control);
    cursor: default;
  }
  [role="menuitemradio"]:hover,
  [role="menuitemradio"]:focus-visible {
    background: var(--sel-focus);
  }
  .check {
    display: inline-flex;
    flex: none;
    width: var(--sp-4);
    padding-top: 2px;
    color: var(--accent);
  }
  .text {
    display: flex;
    flex-direction: column;
  }
  .line {
    font: var(--t-small);
    color: var(--text-2);
  }
</style>
