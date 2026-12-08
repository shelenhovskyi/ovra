<script lang="ts">
// The commit box: what changed, and one Commit button that names what it
// commits. Without staging it commits every change (staging them first);
// with staging, what is staged. Mod+Enter anywhere in the box commits. Commit
// says why it waits only once pressed; a hook's output is shown when the
// commit fails, and a short line names the commit when it is made.
import { tick } from "svelte";
import { formatShortcut, isApple } from "../keys/shortcut";
import type { RepoStatus } from "../lib/protocol";
import type { Assist } from "./assist.svelte";
import { focusNextStep } from "./focus";
import { changedFiles, fileLists, type GitModel } from "./model.svelte";

let {
  model,
  status,
  assist,
  staging,
  quiet = false,
}: {
  model: GitModel;
  status: RepoStatus;
  assist: Assist;
  staging: boolean;
  /** Another button is the panel's next step (Upload, say): Commit is not filled. */
  quiet?: boolean;
} = $props();

const shortcut = formatShortcut("Mod+Enter", isApple());
/** The person's own text that an agent's draft replaced, for Undo. */
let replaced = $state<string | null>(null);
let box = $state<HTMLTextAreaElement>();
/** Commit was pressed while it could not commit: say why. */
let tried = $state(false);

// An agent drafted a message: it goes in the box, for the person to edit and commit.
$effect(() => {
  const draft = assist.draft;
  if (draft == null) return;
  assist.draft = null;
  replaced = model.message.trim() && model.message !== draft ? model.message : null;
  model.message = draft;
  void tick().then(() => box?.focus());
});

function undoDraft(): void {
  if (replaced === null) return;
  model.message = replaced;
  replaced = null;
  box?.focus();
}

/** Files the commit takes: what is staged, or without staging every change. */
const count = $derived(staging ? fileLists(status.files).staged.length : changedFiles(status.files).length);
/** Changes to stage before committing, without staging. */
const unstaged = $derived(
  staging ? [] : fileLists(status.files).changes.flatMap((f) => (f.from ? [f.path, f.from] : [f.path])),
);
const files = (n: number) => `${n} ${n === 1 ? "file" : "files"}`;
const label = $derived(model.amend ? "Change last commit" : count === 0 ? "Commit" : `Commit ${files(count)}`);
/** The button's own word: the files are listed right above it; its accessible name and tooltip say how many. */
const word = $derived(model.amend ? "Change" : "Commit");

/** One line at rest, growing with the message up to the box's highest. */
function grow(): void {
  if (!box) return;
  box.style.height = "auto";
  box.style.height = `${box.scrollHeight + 2}px`;
}
$effect(() => {
  void model.message;
  grow();
});
const why = $derived.by(() => {
  if (!model.amend && count === 0) return "Stage the files to commit first.";
  if (!model.message.trim() && !model.amend) return "Write what you changed first.";
  return null;
});

/** Blanks the reason for a moment, so that its live region reads it out again. */
let repeating = $state(false);

/** A commit asked for, maybe still waiting for a stage or the like to finish. */
let committing = false;

async function commit(): Promise<void> {
  if (committing) return;
  committing = true;
  try {
    // Pressed while a stage, say, still runs: commit once it is done, not never.
    if (model.busy) await model.idle();
    await commitNow();
  } finally {
    committing = false;
  }
}

async function commitNow(): Promise<void> {
  if (model.busy) return;
  if (why) {
    // Say why nothing happened, where it shows, and once more on each press.
    tried = true;
    repeating = true;
    await tick();
    repeating = false;
    if (!model.message.trim()) box?.focus();
    return;
  }
  if (unstaged.length > 0 && !(await model.stage(unstaged))) return;
  if (await model.commit(model.message.trim(), model.amend)) {
    model.message = "";
    replaced = null;
    tried = false;
    model.amend = false;
    // The box may go with the changes: focus goes on to Send or the next change.
    await tick();
    focusNextStep();
  }
}

function cancelAmend(): void {
  model.amend = false;
  box?.focus();
}

function onkeydown(event: KeyboardEvent): void {
  if (event.code !== "Enter" || !(event.ctrlKey || event.metaKey)) return;
  event.preventDefault();
  if (!event.repeat) void commit();
}
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="commit" role="group" aria-label="Commit" {onkeydown}>
  {#if model.amend}
    <p class="hint" data-testid="git-amend">
      Changes the last commit: its message{count ? ", and adds these files" : ""}. An empty message keeps the old one.
      <button type="button" class="btn sm" onclick={cancelAmend}>Cancel</button>
    </p>
  {/if}
  <div class="field">
    <label class="message">
      <span class="visually-hidden">Commit message</span>
      <textarea
        class="bare"
        rows="1"
        spellcheck="true"
        placeholder="Commit message"
        aria-keyshortcuts={isApple() ? "Meta+Enter" : "Control+Enter"}
        bind:value={model.message}
        bind:this={box}
      ></textarea>
    </label>
    <button
      type="button"
      class="btn sm"
      class:primary={!quiet}
      data-testid="git-commit"
      aria-label={label}
      aria-disabled={!!why || model.busy}
      aria-describedby={why && tried ? "git-commit-why" : undefined}
      aria-keyshortcuts={isApple() ? "Meta+Enter" : "Control+Enter"}
      title="{label} ({shortcut})"
      onclick={commit}>{word}</button
    >
  </div>
  {#if replaced !== null}
    <p class="hint" data-testid="git-draft-replaced">
      An agent replaced your message.
      <button type="button" class="btn sm" onclick={undoDraft}>Undo</button>
    </p>
  {/if}
  <!-- Each message shows once, here, and is read out from here. -->
  <div class="said" role="status">
    {#if why && tried}
      <p class="hint" id="git-commit-why">{repeating ? "" : why}</p>
    {/if}
    {#if model.committed && model.error?.scope !== "commit"}
      <p class="ok" data-testid="git-committed">
        Committed {model.committed.commit.id.slice(0, 7)}: {model.committed.commit.summary}
      </p>
    {/if}
  </div>
  {#if !status.head && !model.committed}
    <p class="hint" data-testid="git-first-commit">A commit saves a version of your files that you can go back to.</p>
  {/if}
  {#if model.error?.scope === "commit"}
    <div class="error" role="alert" data-testid="git-commit-error">
      <p>{model.error.message}</p>
      {#if model.error.output}
        <pre>{model.error.output}</pre>
      {/if}
    </div>
  {:else if model.committed}
    {#if model.committed.output.trim()}
      <details>
        <summary>Output of git and hooks</summary>
        <pre>{model.committed.output}</pre>
      </details>
    {/if}
  {/if}
</div>

<style>
  .commit {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
  }
  /* A chat-like box: the message and Commit in one capsule, --sp-1 in on every side.
     The capsule draws the only edge; on one line the field is as tall as Commit. */
  .field {
    display: flex;
    align-items: flex-end;
    gap: var(--sp-1);
    padding: var(--sp-1);
    background: var(--s2);
    border: 1px solid var(--separator);
    border-radius: calc(var(--ctl-sm) / 2 + var(--sp-1));
  }
  .field:focus-within {
    border-color: var(--accent);
  }
  .message {
    display: flex;
    flex: 1;
    min-width: 0;
  }
  /* No edge, ring or margin of its own (WebKit gives a textarea some): the capsule shows the focus. */
  textarea {
    display: block;
    width: 100%;
    box-sizing: border-box;
    min-height: var(--ctl-sm);
    margin: 0;
    appearance: none;
    box-shadow: none;
    border-radius: 0;
    max-height: 10lh;
    padding: var(--sp-1) var(--sp-3);
    font: inherit;
    font-size: var(--fs-ui);
    line-height: 20px;
    color: var(--text);
    background: transparent;
    border: 0;
    outline: none;
    resize: none;
  }
  textarea:focus-visible {
    outline: none;
  }
  button:focus-visible,
  summary:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .hint,
  .ok,
  .error p {
    margin: 0;
    font-size: var(--fs-ui);
    color: var(--text-2);
    overflow-wrap: anywhere;
  }
  .ok {
    color: var(--ok);
  }
  .error p {
    color: var(--danger);
  }
  pre {
    max-height: 12em;
    margin: 2px 0 0;
    padding: var(--sp-2) var(--sp-2);
    overflow: auto;
    font-size: var(--fs-ui-sm);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    background: var(--s3);
    border-radius: var(--radius-sm);
  }
  details {
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
