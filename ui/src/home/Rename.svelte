<script lang="ts">
// A card's name, edited in its place: Enter saves, Escape cancels, leaving
// saves. Keys stay in the field, so the board and the window do not see them.
// An empty or unchanged name changes nothing.

let {
  title,
  onsave,
  ondone,
}: {
  title: string;
  onsave: (title: string) => void;
  /** The field is gone; `back` when the person stayed on the board (Enter or Escape). */
  ondone: (back: boolean) => void;
} = $props();

// svelte-ignore state_referenced_locally
let value = $state(title);
let ended = false;

function end(save: boolean, back: boolean): void {
  if (ended) return;
  ended = true;
  const name = value.trim();
  if (save && name && name !== title) onsave(name);
  ondone(back);
}

function onkeydown(event: KeyboardEvent): void {
  event.stopPropagation();
  if (event.code === "Enter" || event.code === "NumpadEnter") {
    event.preventDefault();
    end(true, true);
  } else if (event.code === "Escape") {
    event.preventDefault();
    end(false, true);
  }
}

function select(node: HTMLInputElement): void {
  node.focus();
  node.select();
}
</script>

<input
  class="rename"
  aria-label="Task name"
  spellcheck="false"
  autocomplete="off"
  bind:value
  use:select
  {onkeydown}
  onblur={() => end(true, false)}
/>

<style>
  .rename {
    box-sizing: border-box;
    width: 100%;
    height: var(--ctl);
    padding: 0 var(--sp-3);
    color: var(--text);
    font: var(--t-body);
    background: var(--s1);
    border: 1px solid var(--accent);
    border-radius: var(--r-md);
  }
  .rename:focus-visible {
    outline: 0;
  }
</style>
