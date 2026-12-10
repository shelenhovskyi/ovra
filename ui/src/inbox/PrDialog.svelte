<script lang="ts">
// "Open pull request…": what would be sent, from `pr.prepare`, and the
// person's press that sends it (docs/specs/pr-flow.md). The worker drafted
// the title and body; the person edits them, the base and the branch.
// Without a usable `gh` it only says how to get one; with conflicts it
// offers to ask the worker to update instead.

import { onMount, tick } from "svelte";
import { scrollEnd } from "../kit/scroll-end";
import type { PrPrepared, ReviewItem } from "../lib/protocol";
import { openTerminalIn } from "../terminal/open-in";
import { fileSummary } from "./describe";
import KeyLine from "./KeyLine.svelte";
import { ghAccount, ghProblem, protectedWarning } from "./pull-request";
import { message as errorText, type ReviewInbox } from "./reviews.svelte";

let {
  inbox,
  item,
  onclose,
}: {
  inbox: ReviewInbox;
  item: ReviewItem;
  /** With the text to announce, when something was sent. */
  onclose: (said?: string) => void;
} = $props();

let dialog = $state<HTMLDialogElement>();
let prepared = $state<PrPrepared | null>(null);
let error = $state<string | null>(null);
let checking = $state(false);
let sending = $state(false);
let base = $state("");
let branch = $state("");
let title = $state("");
let body = $state("");
let draft = $state(true);
/** The person chose to publish the protected files listed too. */
let includeProtected = $state(false);
/**
 * The files the person looked at in Reviews: what Create sends. Kept
 * changes were looked at before the keep; what the dialog first lists is them.
 */
// svelte-ignore state_referenced_locally
let reviewed = $state(item.fingerprint);

const problem = $derived(prepared ? ghProblem(prepared.gh) : null);
const account = $derived(prepared ? ghAccount(prepared.gh) : null);
/** The worker's files moved on since the person looked at them in Reviews. */
const moved = $derived(prepared !== null && prepared.fingerprint !== reviewed);
/** Files the review marks: they go out only when the person ticks the box. */
const marked = $derived(prepared ? prepared.files.filter((f) => f.protected).map((f) => f.path) : []);
const missing = $derived(
  [
    !title.trim() && "a title",
    !base.trim() && "a base branch",
    !branch.trim() && "a branch name",
    marked.length > 0 && !includeProtected && "the box for the protected files ticked",
  ].filter((m): m is string => typeof m === "string"),
);
const canCreate = $derived(
  prepared !== null && !problem && prepared.conflicts.length === 0 && !moved && missing.length === 0,
);

onMount(() => {
  dialog?.showModal();
  void load(null, true);
});

/** Asks what would be sent; `fill` also takes the drafted fields. */
async function load(asked: string | null, fill: boolean): Promise<void> {
  checking = true;
  try {
    const next = await inbox.preparePr(item.id, asked);
    prepared = next;
    error = null;
    if (fill && reviewed === null && item.can_publish_kept) reviewed = next.fingerprint;
    if (fill) {
      ({ base, branch, title, body } = next);
      await tick();
      dialog?.querySelector<HTMLElement>("[data-first]")?.focus();
    }
  } catch (err) {
    error = errorText(err);
  } finally {
    checking = false;
  }
}

/**
 * The person removed a line the key warning named, or put it back. What
 * they see now counts as reviewed only when nothing had moved before the
 * press and the files are exactly what the core's answer named (`after`):
 * anything else stays "changed since you looked".
 */
async function keysChanged(before: string | null, after: string | null): Promise<void> {
  const intact = prepared !== null && prepared.fingerprint === reviewed && before === reviewed;
  await load(base.trim() || null, false);
  if (intact && after !== null && prepared?.fingerprint === after) reviewed = after;
}

/** A new base changes what conflicts: ask again, keeping the person's edits. */
function baseChanged(): void {
  if (prepared && base.trim() && base.trim() !== prepared.base) void load(base.trim(), false);
}

async function create(): Promise<void> {
  if (!prepared || !canCreate || sending) return;
  sending = true;
  const sent = {
    remote: prepared.remote,
    base: base.trim(),
    branch: branch.trim(),
    title: title.trim(),
    body,
    draft,
  };
  const pr = await inbox.createPr(item.id, sent, reviewed, marked.length > 0 && includeProtected);
  sending = false;
  if (pr) onclose(`Pull request #${pr.number} opened.`);
  else error = inbox.error;
}

async function askUpdate(): Promise<void> {
  if (!prepared || sending) return;
  sending = true;
  const asked = await inbox.askUpdate(item.id, prepared.remote, prepared.base);
  sending = false;
  if (asked) onclose("Asked the agent to update. Review its changes again when it is done.");
  else error = inbox.error;
}

function onkeydown(event: KeyboardEvent): void {
  if (event.code === "Escape") {
    // The dialog's own: Reviews behind it stays open.
    event.preventDefault();
    event.stopPropagation();
    onclose();
  } else if (event.code === "Enter" && (event.ctrlKey || event.metaKey)) {
    event.preventDefault();
    void create();
  }
}
</script>

<dialog
  class="pr"
  aria-labelledby="pr-dialog-title"
  aria-describedby="pr-dialog-what"
  data-testid="pr-dialog"
  bind:this={dialog}
  oncancel={(event) => {
    event.preventDefault();
    onclose();
  }}
  {onkeydown}
>
  <h2 id="pr-dialog-title">Open pull request</h2>
  <p class="hint" id="pr-dialog-what">
    Ovra commits exactly what you reviewed onto the base branch and pushes it with your own GitHub CLI.
  </p>
  {#if error}<p class="error" role="alert">{error}</p>{/if}

  {#if !prepared}
    {#if checking}<p class="hint" role="status">Getting ready…</p>{/if}
  {:else}
    {#if problem}
      <div class="warn" role="note" data-testid="pr-no-gh">
        <p>{problem}</p>
        <button class="btn sm" type="button" data-first onclick={() => {
            openTerminalIn("");
            onclose();
          }}>Open terminal</button
        >
      </div>
    {:else}
      <p class="where" data-testid="pr-where">
        To <span class="mono">{prepared.remote}</span>{prepared.host ? ` (${prepared.host})` : ""}{account
          ? ` · ${account}`
          : ""}
      </p>
    {/if}

    <div class="row">
      <label class="field">
        Base branch
        <input type="text" class="mono" bind:value={base} onchange={baseChanged} spellcheck="false" autocorrect="off" />
      </label>
      <label class="field">
        New branch
        <input type="text" class="mono" bind:value={branch} spellcheck="false" autocorrect="off" />
      </label>
    </div>

    <ul class="files" aria-label="Files in the pull request" {@attach scrollEnd}>
      {#each prepared.files as file (file.path)}
        <li>
          <span class="mono">{file.path}</span> <span class="hint">{fileSummary(file)}</span>{#if file.protected}
            <span class="tag">protected</span>{/if}
        </li>
      {/each}
    </ul>

    <KeyLine {inbox} items={[item]} onchanged={(before, after) => void keysChanged(before, after)} />

    {#if marked.length > 0}
      <div class="warn" role="note" data-testid="pr-protected">
        <p>{protectedWarning(marked)}</p>
        <label class="check">
          <input type="checkbox" data-testid="pr-include-protected" bind:checked={includeProtected} />
          Publish the protected files too
        </label>
      </div>
    {/if}

    {#if prepared.conflicts.length > 0}
      <div class="warn" role="note" data-testid="pr-conflicts">
        <p>
          These files conflict with {prepared.remote}/{prepared.base}: {prepared.conflicts.join(", ")}. The worker
          must merge it first.
        </p>
        <button class="btn sm" type="button" aria-disabled={sending} onclick={askUpdate}>Ask the agent to update</button>
      </div>
    {/if}
    {#if moved}
      <p class="warn" role="note">The copy's files changed since you looked. Close this and review them again.</p>
    {/if}

    {#if !problem}
      <label class="field">
        Title
        <input type="text" bind:value={title} data-first />
      </label>
      <label class="field">
        Description
        <textarea rows="5" bind:value={body}></textarea>
      </label>
      <label class="check">
        <input type="checkbox" bind:checked={draft} />
        Draft
      </label>
    {/if}
  {/if}

  <div class="buttons">
    {#if prepared && !problem && prepared.conflicts.length === 0}
      <button
        type="button"
        class="btn primary"
        aria-disabled={!canCreate || sending}
        aria-describedby={missing.length > 0 ? "pr-dialog-missing" : undefined}
        onclick={create}>{sending ? "Creating…" : "Create pull request"}</button
      >
    {/if}
    <button class="btn quiet" type="button" onclick={() => onclose()}>Cancel</button>
  </div>
  {#if prepared && !problem && missing.length > 0}
    <p class="hint" id="pr-dialog-missing">Needs {missing.join(", ")}.</p>
  {/if}
</dialog>

<style>
  dialog {
    width: min(560px, calc(100vw - 48px));
    max-height: calc(100vh - 48px);
    padding: var(--sp-5) var(--sp-6);
    color: var(--text);
    background: var(--s4);
    border: 0;
    border-radius: var(--radius-lg);
    box-shadow: var(--card-shadow);
    font-size: 14px;
  }
  dialog::backdrop {
    background: var(--scrim);
  }
  dialog > * + * {
    margin-top: var(--sp-3);
  }
  h2 {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
  }
  p {
    margin: 0;
  }
  .hint,
  .where {
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
  .mono {
    font-family: var(--mono);
  }
  .error {
    color: var(--danger);
  }
  .warn {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--sp-2);
    padding: var(--sp-2) var(--sp-3);
    color: var(--text);
    background: var(--warn-soft);
    border-radius: var(--radius);
  }
  .row {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--sp-3);
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
  input[type="text"],
  textarea {
    box-sizing: border-box;
    width: 100%;
    min-height: var(--control-h);
    padding: var(--sp-2) var(--sp-3);
    font: inherit;
    font-size: 14px;
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--radius-sm);
  }
  input.mono {
    font-family: var(--mono);
  }
  textarea {
    resize: vertical;
  }
  .files {
    max-height: 140px;
    overflow: auto;
    margin: var(--sp-3) 0 0;
    padding: 0 0 var(--end-room, 0px);
    list-style: none;
    font-size: var(--fs-ui);
  }
  .files li {
    padding: 2px 0;
    overflow-wrap: anywhere;
  }
  .tag {
    padding: 0 var(--sp-2);
    font-size: var(--fs-ui-sm);
    color: var(--text);
    background: var(--warn-soft);
    border-radius: var(--radius-sm);
  }
  .check {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
  }
  input[type="checkbox"] {
    accent-color: var(--accent);
  }
  .buttons {
    display: flex;
    gap: var(--sp-2);
    justify-content: flex-end;
  }
  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  @media (forced-colors: active) {
    dialog,
    .warn {
      border: 1px solid CanvasText;
    }
    button[aria-disabled="true"] {
      color: GrayText;
    }
  }
</style>
