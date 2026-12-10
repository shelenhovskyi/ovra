<script lang="ts">
// The person's own message edited in place, as in Claude's own app (docs/specs/edit-message.md): its words in a
// field with Cancel and Save. Enter saves, Shift+Enter breaks the line, Escape leaves the words as they were.
// Saving the same words, or none, only closes it. `onsendfrom`, on an earlier message, offers Send from here: go
// back to before it and send the new words from there (docs/specs/rewind.md).
let {
  text,
  onsave,
  oncancel,
  onsendfrom,
}: {
  text: string;
  onsave: (text: string) => void;
  oncancel: () => void;
  onsendfrom?: (text: string) => void;
} = $props();

// svelte-ignore state_referenced_locally
let draft = $state(text);

function save(): void {
  if (draft.trim() && draft.trimEnd() !== text.trimEnd()) onsave(draft);
  else oncancel();
}

/**
 * Focus the field; once it goes (saved or cancelled) and focus fell to the page, give it back to the message's Edit
 * button, or the message itself, found again by its key as the line is drawn anew (round 13, KEY-3).
 */
function field(el: HTMLTextAreaElement): () => void {
  el.focus();
  const line = el.closest<HTMLElement>("[data-entry], [data-copy-message]");
  const name = line?.hasAttribute("data-entry") ? "data-entry" : "data-copy-message";
  const key = line?.getAttribute(name);
  const root = line?.parentElement;
  return () =>
    requestAnimationFrame(() => {
      const now = document.activeElement;
      if ((now && now !== document.body) || !root || key == null) return;
      const again = root.querySelector<HTMLElement>(`:scope > [${name}="${CSS.escape(key)}"]`);
      (again?.querySelector<HTMLElement>('[data-testid="edit-message"]') ?? again)?.focus();
    });
}

function keys(event: KeyboardEvent): void {
  if (event.isComposing) return;
  if ((event.code === "Enter" || event.code === "NumpadEnter") && !event.shiftKey) {
    event.preventDefault();
    save();
  } else if (event.code === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    oncancel();
  }
}
</script>

<textarea
  class="edit-field"
  aria-label="Edit your message"
  data-testid="edit-field"
  rows={Math.min(12, draft.split("\n").length)}
  bind:value={draft}
  onkeydown={keys}
  {@attach field}
></textarea>
<span class="edit-acts">
  <button type="button" class="btn quiet sm" onclick={oncancel}>Cancel</button>
  {#if onsendfrom}
    <button
      type="button"
      class="btn sm"
      data-testid="edit-send-from"
      title="Go back to before this message and send the new words from there"
      disabled={!draft.trim()}
      onclick={() => onsendfrom(draft)}>Send from here</button
    >
  {/if}
  <button type="button" class="btn primary sm" data-testid="edit-save" disabled={!draft.trim()} onclick={save}
    >Save</button
  >
</span>

<style>
  .edit-field {
    display: block;
    width: 100%;
    padding: 0;
    font: inherit;
    color: inherit;
    background: transparent;
    border: none;
    resize: none;
    outline: none;
  }
  .edit-acts {
    display: flex;
    justify-content: flex-end;
    gap: var(--btn-gap);
    margin-top: var(--sp-2);
  }
</style>
