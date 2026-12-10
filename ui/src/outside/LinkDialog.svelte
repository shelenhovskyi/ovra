<script lang="ts">
// What an `ovra://` link needs the person for (`./links.ts`): the clone
// form filled in from a clone link, where only their press clones, or a
// line that the linked task or project is not on this computer.
import { onMount } from "svelte";
import type { Transport } from "../lib/transport";
import type { Workspace } from "../shell/workspace.svelte";
import { FolderOpener } from "../tree/folder-opener.svelte";
import { cloneStageText, repoFolder, shortPath } from "../tree/start";
import type { LinkAsk } from "./links";

let {
  transport,
  workspace,
  ask,
  onclose,
}: { transport: Transport; workspace: Workspace; ask: LinkAsk; onclose: () => void } = $props();

// svelte-ignore state_referenced_locally
const opener = new FolderOpener(transport, (project) => {
  workspace.openPath = null;
  workspace.mode = "view";
  workspace.project = project;
});

let dialog = $state<HTMLDialogElement>();
let cancel = $state<HTMLButtonElement>();
// svelte-ignore state_referenced_locally
let name = $state(ask.kind === "clone" ? repoFolder(ask.url) : "");
let parent = $state("");

onMount(() => {
  dialog?.showModal();
  if (ask.kind !== "clone") return;
  // A page can send a clone link while the person types elsewhere: their
  // next Enter must not clone, so focus starts on Cancel, not on a field.
  cancel?.focus();
  void transport
    .call({ method: "projects.folders", params: {} })
    .then((r) => {
      if (!parent) parent = r.data.path;
    })
    .catch(() => {});
});

function close(): void {
  if (opener.cloning) return;
  onclose();
}

async function changeParent(): Promise<void> {
  const picked = await transport.pickFolder?.().catch(() => null);
  if (picked) parent = picked;
}

async function clone(event: SubmitEvent): Promise<void> {
  event.preventDefault();
  if (ask.kind === "clone" && (await opener.clone(ask.url, parent.trim(), name.trim()))) onclose();
}
</script>

<dialog
  aria-labelledby="link-dialog-title"
  data-testid="link-dialog"
  bind:this={dialog}
  oncancel={(event) => {
    event.preventDefault();
    close();
  }}
>
  {#if ask.kind === "clone"}
    <form onsubmit={clone}>
      <h2 id="link-dialog-title">Clone this repository?</h2>
      <p class="mono" data-testid="link-clone-url">{ask.url}</p>
      <label class="field">
        Name
        <input type="text" bind:value={name} readonly={opener.cloning !== null} spellcheck="false" autocorrect="off" autocomplete="off" />
      </label>
      {#if opener.native}
        <p class="hint">
          {parent ? `In ${shortPath(parent)}` : "Choose where it goes."}
          <button type="button" class="btn quiet sm link" disabled={opener.busy} onclick={() => void changeParent()}
            >{parent ? "Change…" : "Choose…"}</button
          >
        </p>
      {:else}
        <label class="field">
          In folder
          <input type="text" bind:value={parent} readonly={opener.cloning !== null} spellcheck="false" autocorrect="off" autocomplete="off" />
        </label>
      {/if}
      {#if opener.cloning}
        {@const counted = opener.cloning.stage !== "connecting"}
        <p class="hint" role="status">
          {cloneStageText(opener.cloning.stage)}{counted ? ` · ${opener.cloning.percent}%` : ""}
        </p>
      {/if}
      {#if opener.error}<p class="error" role="alert">{opener.error}</p>{/if}
      <div class="buttons">
        {#if opener.cloning}
          <button type="button" class="btn" disabled={opener.cloning.id === null} onclick={() => void opener.cancelClone()}
            >Stop</button
          >
        {:else}
          <button type="submit" class="btn primary" disabled={opener.busy || !parent.trim() || !name.trim()}>Clone</button>
          <button type="button" class="btn quiet" bind:this={cancel} onclick={close}>Cancel</button>
        {/if}
      </div>
    </form>
  {:else}
    <h2 id="link-dialog-title">This {ask.what} is not on this computer</h2>
    <div class="buttons">
      <button type="button" class="btn primary" onclick={close}>OK</button>
    </div>
  {/if}
</dialog>

<style>
  dialog {
    width: min(480px, calc(100vw - 48px));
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
  form,
  dialog {
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
  }
  dialog:not([open]) {
    display: none;
  }
  h2 {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
  }
  p {
    margin: 0;
  }
  .mono {
    font-family: var(--mono);
    overflow-wrap: anywhere;
  }
  .hint {
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
  .error {
    color: var(--danger);
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
  input[type="text"] {
    box-sizing: border-box;
    width: 100%;
    min-height: var(--control-h);
    padding: var(--sp-2) var(--sp-3);
    font: inherit;
    font-size: 14px;
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--radius-pill);
  }
  .buttons {
    display: flex;
    flex-direction: row-reverse;
    justify-content: flex-start;
    gap: var(--btn-gap);
  }
</style>
