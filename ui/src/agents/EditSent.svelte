<script lang="ts">
// The person's own message edited in place, as in Claude's own app (docs/specs/edit-message.md): its words in a
// field with Cancel and Save. Enter saves, Shift+Enter breaks the line, Escape leaves the words as they were.
// Saving the same words, or none, only closes it.
let {
  text,
  onsave,
  oncancel,
}: {
  text: string;
  onsave: (text: string) => void;
  oncancel: () => void;
} = $props();

// svelte-ignore state_referenced_locally
let draft = $state(text);

function save(): void {
  if (draft.trim() && draft.trimEnd() !== text.trimEnd()) onsave(draft);
  else oncancel();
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
  {@attach (el) => el.focus()}
></textarea>
<span class="edit-acts">
  <button type="button" class="btn quiet sm" onclick={oncancel}>Cancel</button>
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
