<script lang="ts">
// The one decision bar inside a task (docs/specs/task-view.md): what changed,
// each file's diff one press away, and Keep changes, Discard… and Ask for
// changes; Open in Reviews sits on the line that says what changed. Only for plain reviews (task-decision.ts); the others say
// "Review" and open Reviews. A task in this folder (direct mode) already
// changed the person's files, so Discard is "Undo these changes" there: one
// press, since the task can put them back (AfterUndo.svelte), and the core
// restores only what it knows is the agent's (direct.rs).
// As there, nothing is kept unseen: Keep waits
// until each file's diff has been on screen, read from the same version of
// the files that Keep would land (the item's fingerprint).
import { tick, untrack } from "svelte";
import type { ReviewItem } from "../lib/protocol";
import { fileName } from "./describe";
import MiniDiff from "./MiniDiff.svelte";
import { message, type ReviewInbox } from "./reviews.svelte";
import { changeLine } from "./task-decision";

let {
  inbox,
  item,
  onreviews,
}: {
  inbox: ReviewInbox;
  item: ReviewItem;
  /** Opens Reviews on this item: for commits, pull requests and a closer look. */
  onreviews: () => void;
} = $props();

/**
 * What Reviews' "look closer" says about the item (a test deleted, a check
 * silenced): until it answers Keep waits, and any warning, or no answer,
 * sends the decision to Reviews, where the warnings show.
 */
let closer = $state<"asking" | "none" | "some">("asking");
$effect(() => {
  void inbox.changes;
  const id = item.id;
  untrack(() => {
    closer = "asking";
    inbox
      .warnings(id)
      .then((found) => {
        if (current(id)) closer = found.length === 0 ? "none" : "some";
      })
      .catch(() => {
        if (current(id)) closer = "some";
      });
  });
});

/** Answers that come after the view went away are dropped. */
let alive = true;
$effect(() => () => {
  alive = false;
});
/** Whether an answer for item `id` still belongs on screen. */
const current = (id: string): boolean => alive && id === item.id;

type Diff = { patch: string | null; fingerprint: string | null; error: string | null };

/** The diffs read so far, by path; reread when the core says the item changed. */
let diffs = $state<Record<string, Diff>>({});
/** Files whose diff the person opened. */
let opened = $state<string[]>([]);
let confirming = $state(false);
let asking = $state(false);
let comment = $state("");
let said = $state("");
let box = $state<HTMLTextAreaElement>();

const busy = $derived(inbox.busy.includes(item.id));
/** The changes are in the person's folder already (In this folder): undone, not discarded. */
const inFolder = $derived(item.mode === "direct");
/** The diff of each file was on screen, from the version Keep would land. */
const seenAll = $derived(
  closer === "none" &&
    item.files.every((f) => {
      const d = diffs[f.path];
      return (
        opened.includes(f.path) && d?.patch != null && (item.fingerprint === null || d.fingerprint === item.fingerprint)
      );
    }),
);

// The first file opens at once; the item changing reads every open diff again.
$effect(() => {
  void inbox.changes;
  const id = item.id;
  const first = item.files[0]?.path;
  untrack(() => {
    if (first && opened.length === 0) opened = [first];
    for (const path of opened) void load(id, path);
  });
});

async function load(id: string, path: string): Promise<void> {
  try {
    const { patch, fingerprint } = await inbox.diff(id, path);
    if (current(id)) diffs = { ...diffs, [path]: { patch, fingerprint, error: null } };
  } catch (err) {
    if (current(id)) diffs = { ...diffs, [path]: { patch: null, fingerprint: null, error: message(err) } };
  }
}

function toggle(path: string, open: boolean): void {
  if (open && !opened.includes(path)) {
    opened = [...opened, path];
    void load(item.id, path);
  }
}

async function keep(): Promise<void> {
  if (busy || !seenAll) return;
  // The diffs must be of the files Keep lands: if the agent changed them since, read again first.
  if (item.fingerprint && item.files.some((f) => diffs[f.path]?.fingerprint !== item.fingerprint)) {
    await inbox.recheck();
    return;
  }
  if (await inbox.approve(item.id, null)) said = "Kept.";
}

async function discard(): Promise<void> {
  if (busy) return;
  if (await inbox.reject(item.id)) {
    confirming = false;
    said = "Discarded.";
  }
}

async function undo(): Promise<void> {
  if (busy) return;
  await inbox.reject(item.id);
}

async function ask(): Promise<void> {
  asking = true;
  await tick();
  box?.focus();
}

async function send(): Promise<void> {
  const text = comment.trim();
  if (!text || busy) return;
  if (await inbox.comment(item.id, text)) {
    comment = "";
    asking = false;
    said = "Sent. The agent works on it.";
  }
}
</script>

<section class="decision" aria-label="Decide on the changes" data-testid="task-decision">
  {#if closer === "some"}
    <p class="hint" data-testid="task-decision-closer">Some changes need a closer look.</p>
    <div class="buttons">
      <button type="button" class="btn primary sm" onclick={onreviews}>Review</button>
    </div>
  {:else}
  <p class="what">
    <span>{changeLine(item)}{inFolder ? " · in your folder" : ""}</span>
    <button type="button" class="btn quiet sm" title="Commit, pull request and more" onclick={onreviews}
      >Open in Reviews</button
    >
  </p>
  <ul class="files">
    {#each item.files as file (file.path)}
      {@const d = diffs[file.path]}
      <li>
        <details
          open={opened.includes(file.path)}
          ontoggle={(e) => toggle(file.path, e.currentTarget.open)}
          data-testid="task-decision-file"
        >
          <summary title={file.path}
            ><span class="name">{fileName(file)}</span><span class="meta">+{file.additions} −{file.deletions}</span></summary
          >
          {#if d?.error}
            <p class="error" role="alert">Could not load the diff: {d.error}</p>
          {:else if d?.patch}
            <div class="diff"><MiniDiff patch={d.patch} /></div>
          {:else if d?.patch === ""}
            <p class="hint">No changes to the content.</p>
          {:else if d?.patch === null}
            <p class="hint">No diff for this file.</p>
          {:else}
            <p class="hint">Loading…</p>
          {/if}
        </details>
      </li>
    {/each}
  </ul>
  {#if !seenAll}
    <p class="hint" id="task-keep-why">
      {closer === "asking" ? "Checking the changes…" : "Keep changes waits until you have opened each file."}
    </p>
  {/if}
  {#if inbox.error}<p class="error" role="alert">{inbox.error}</p>{/if}
  {#if asking}
    <form
      class="ask"
      onsubmit={(e) => {
        e.preventDefault();
        void send();
      }}
    >
      <label for="task-ask">What should change?</label>
      <textarea
        id="task-ask"
        rows="2"
        bind:this={box}
        bind:value={comment}
        onkeydown={(e) => {
          if (e.code === "Enter" && (e.metaKey || e.ctrlKey)) {
            e.preventDefault();
            void send();
          }
        }}
      ></textarea>
      <div class="buttons">
        <button type="button" class="btn quiet sm" onclick={() => (asking = false)}>Cancel</button>
        <button type="submit" class="btn primary sm" aria-disabled={busy || !comment.trim()}>Send</button>
      </div>
    </form>
  {:else if confirming}
    <div class="confirm" role="group" aria-labelledby="task-discard-hint">
      <p id="task-discard-hint">The changes leave the separate copy. Your folder is not touched.</p>
      <div class="buttons">
        <button type="button" class="btn quiet sm" data-cancel onclick={() => (confirming = false)}>Cancel</button>
        <button type="button" class="btn danger sm" aria-disabled={busy} onclick={() => void discard()}
          >Discard the changes</button
        >
      </div>
    </div>
  {:else}
    <div class="buttons bar">
      <button
        type="button"
        class="btn primary sm"
        aria-disabled={busy || !seenAll}
        aria-describedby={seenAll ? undefined : "task-keep-why"}
        data-testid="task-keep"
        onclick={() => void keep()}>Keep changes</button
      >
      {#if inFolder}
        <button
          type="button"
          class="btn sm"
          aria-disabled={busy}
          title="Puts the files this task changed back as they were. Files changed since stay as they are."
          data-testid="task-undo"
          onclick={() => void undo()}>Undo these changes</button
        >
      {:else}
        <button
          type="button"
          class="btn danger sm"
          aria-disabled={busy}
          onclick={async () => {
            confirming = true;
            await tick();
            // Start on the safe choice, so a second Enter does not discard.
            document.querySelector<HTMLElement>("[data-testid=task-decision] [data-cancel]")?.focus();
          }}>Discard…</button
        >
      {/if}
      <button type="button" class="btn sm" onclick={() => void ask()}>Ask for changes</button>
    </div>
  {/if}
  {/if}
  <p class="said" aria-live="polite">{said}</p>
</section>

<style>
  .decision {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  .what {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-2);
    margin: 0;
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
  .files {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
  }
  summary {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-height: var(--ctl-sm);
    cursor: pointer;
    font-size: var(--fs-ui);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--mono);
  }
  .meta {
    flex: none;
    color: var(--text-2);
    font-variant-numeric: tabular-nums;
  }
  .diff {
    max-height: 320px;
    overflow: auto;
    border-radius: var(--r-control);
    background: var(--s1);
  }
  .hint,
  .error,
  .said,
  .confirm p {
    margin: 0;
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .error {
    color: var(--danger);
  }
  .said:empty {
    display: none;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-2);
  }
  .confirm .buttons,
  .ask .buttons {
    justify-content: flex-end;
    margin-top: var(--sp-2);
  }
  .ask {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
  }
  .ask label {
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  textarea {
    font: inherit;
    resize: vertical;
  }
</style>
