<script lang="ts">
// The reply box at the foot of a conversation: one line that grows with what
// is typed, up to a few, and a round Send beside it. It sits under the
// conversation, never over it (Screen's foot), and rises with the keyboard.
// `extra` goes between the box and Send.
import type { Snippet } from "svelte";

let {
  value = $bindable(""),
  label,
  placeholder,
  busy = false,
  onsend,
  extra,
}: {
  value?: string;
  label: string;
  placeholder: string;
  busy?: boolean;
  onsend: () => void;
  extra?: Snippet;
} = $props();

let field = $state<HTMLTextAreaElement>();

/** Grows to fit, up to the cap in CSS; shrinks back once sent. */
$effect(() => {
  void value;
  if (!field) return;
  field.style.height = "auto";
  field.style.height = `${field.scrollHeight}px`;
});

function submit(event: SubmitEvent): void {
  event.preventDefault();
  if (!busy && value.trim()) onsend();
}
</script>

<form class="compose" onsubmit={submit}>
  <textarea bind:this={field} aria-label={label} {placeholder} rows="1" bind:value></textarea>
  {@render extra?.()}
  <button type="submit" class="send" aria-label="Send" title="Send" aria-disabled={busy || !value.trim()}>
    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 19V5M5 12l7-7 7 7" /></svg>
  </button>
</form>

<style>
  .compose {
    display: flex;
    align-items: flex-end;
    gap: var(--sp-2);
  }
  textarea {
    flex: 1;
    min-height: max(44px, 2.75rem);
    max-height: 8.5rem;
    padding: var(--sp-2) var(--sp-4);
    border-radius: 1.375rem;
    border: 1px solid var(--separator);
    background: var(--s1);
    resize: none;
    overflow-y: auto;
  }
  textarea:focus {
    outline: none;
    border-color: var(--accent);
  }
  .send {
    flex: none;
    display: grid;
    place-items: center;
    width: max(44px, 2.75rem);
    height: max(44px, 2.75rem);
    border-radius: 50%;
    border: 0;
    background: var(--accent);
    color: var(--accent-ink);
  }
  .send[aria-disabled="true"] {
    background: var(--s3);
    color: var(--text-3);
  }
  .send svg {
    width: 1.25rem;
    height: 1.25rem;
    fill: none;
    stroke: currentColor;
    stroke-width: 2.25;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
