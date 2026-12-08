<script lang="ts">
// Edits an item's whole file in place of its text in Skills and
// instructions: the person types, "Save" (or Mod+S) writes it, refused when
// the file changed on disk meanwhile. The typed text is kept in `drafts`
// while the person looks at another item, so nothing typed is lost.
import { untrack } from "svelte";
import { CoreError } from "../lib/transport";
import type { Files } from "./files";

let {
  files,
  draftKey,
  path,
  drafts,
  warning = null,
  done,
}: {
  /** The project's files or the account's. */
  files: Files;
  /** Keys this file's draft: the project and whose files. */
  draftKey: string;
  path: string;
  /** Typed, unsaved text by path and the file time it was typed over, shared with the view. */
  drafts: Map<string, { text: string; mtime: number | null }>;
  /** One sentence shown above the text, for files whose commands run by themselves. */
  warning?: string | null;
  /** Saved (`true`) or given up. */
  done: (saved: boolean) => void;
} = $props();

let file = $state<{ text: string; mtime: number | null } | null>(null);
let text = $state("");
let busy = $state(false);
let error = $state("");

$effect(() => {
  const at = path;
  untrack(() => void load(at));
});

async function load(at: string): Promise<void> {
  try {
    const read = await files.read(at);
    if (at !== path) return;
    if (!read) {
      error = "The file is gone.";
      return;
    }
    // A kept draft saves against the file as it was typed over: a change on
    // disk since then is refused, not written over.
    const draft = drafts.get(`${draftKey}:${at}`);
    file = draft ? { text: read.text, mtime: draft.mtime } : read;
    text = draft?.text ?? read.text;
  } catch (err) {
    if (at === path) error = `Could not read the file: ${message(err)}`;
  }
}

function message(err: unknown): string {
  return err instanceof CoreError ? err.error.message : String(err);
}

function typed(value: string): void {
  if (file && value !== file.text) drafts.set(`${draftKey}:${path}`, { text: value, mtime: file.mtime });
  else drafts.delete(`${draftKey}:${path}`);
}

async function save(): Promise<void> {
  if (busy || !file) return;
  busy = true;
  error = "";
  try {
    await files.write(path, text, file.mtime);
    drafts.delete(`${draftKey}:${path}`);
    done(true);
  } catch (err) {
    error =
      err instanceof CoreError && err.error.code === "conflict"
        ? "The file changed on disk while you were editing. Copy your text, press Cancel and edit again."
        : `Could not save: ${message(err)}`;
  } finally {
    busy = false;
  }
}

function cancel(): void {
  drafts.delete(`${draftKey}:${path}`);
  done(false);
}

function onKeydown(event: KeyboardEvent): void {
  if ((event.metaKey || event.ctrlKey) && !event.altKey && event.code === "KeyS") {
    event.preventDefault();
    event.stopPropagation();
    void save();
  } else if (event.code === "Escape" && file && text === file.text) {
    event.stopPropagation();
    cancel();
  }
}
</script>

<div class="edit" data-testid="catalog-edit">
  {#if warning}<p class="warn">{warning}</p>{/if}
  {#if file}
    <!-- svelte-ignore a11y_autofocus -->
    <textarea
      aria-label={`Text of ${path}`}
      bind:value={text}
      oninput={(event) => typed(event.currentTarget.value)}
      onkeydown={onKeydown}
      spellcheck="false" autocorrect="off"
      autofocus
      data-testid="catalog-edit-text"
    ></textarea>
  {:else if !error}
    <p class="muted" role="status">Reading the file…</p>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <div class="buttons">
    <button type="button" class="btn quiet" onclick={cancel}>Cancel</button>
    <button
      type="button"
      class="btn primary"
      aria-disabled={busy || !file}
      onclick={() => void save()}
      data-testid="catalog-edit-save">Save</button
    >
  </div>
</div>

<style>
  .edit {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    margin-top: var(--sp-3);
  }
  p {
    margin: 0;
  }
  textarea {
    width: 100%;
    min-height: 320px;
    padding: var(--sp-2) var(--sp-3);
    font: var(--t-small);
    font-family: var(--mono);
    box-sizing: border-box;
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--r-md);
    resize: vertical;
  }
  .muted {
    color: var(--text-2);
  }
  .warn {
    color: var(--warn);
  }
  .error {
    color: var(--danger);
  }
  .buttons {
    display: flex;
    gap: var(--btn-gap);
    justify-content: flex-end;
  }
  @media (forced-colors: active) {
    textarea {
      border: 1px solid ButtonText;
    }
  }
</style>
