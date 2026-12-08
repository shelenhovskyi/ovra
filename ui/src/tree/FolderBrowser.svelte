<script lang="ts">
// "Choose a folder" where the window has no system folder dialog: headless
// mode in a browser tab, or a remote machine's window, which lists that
// machine's folders. Starts in the home folder. Click selects, double-click
// or → goes in, ← or Backspace goes up, Enter opens; the path field takes a
// typed path. Open opens the selected folder, or the one shown.
import { onMount, tick } from "svelte";
import type { FolderListing } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import Icon from "../shell/Icon.svelte";
import { type FolderOpener, folderError } from "./folder-opener.svelte";
import { childPath } from "./start";

let { transport, opener, onclose }: { transport: Transport; opener: FolderOpener; onclose: () => void } = $props();

let list = $state<HTMLElement>();
let field = $state<HTMLInputElement>();
let listing = $state<FolderListing | null>(null);
let error = $state<string | null>(null);
let selected = $state(-1);
let typed = $state("");
/** The latest listing asked for: an older answer that arrives later is dropped. */
let asked = 0;

const target = $derived.by(() => {
  if (!listing) return null;
  const folder = listing.folders[selected];
  return folder ? childPath(listing.path, folder.name) : listing.path;
});

/** Where focus was before the dialog took it, read before the dialog shows. */
const before = document.activeElement;

onMount(() => {
  opener.error = null;
  void go(undefined);
  // Focus goes back where it was, if that is still on the page.
  return () => {
    if (before instanceof HTMLElement && before.isConnected) before.focus();
  };
});

/** Lists `path` (the home folder when undefined); a failure keeps the folder shown. */
async function go(path: string | undefined, select?: string): Promise<void> {
  error = null;
  opener.error = null;
  const ask = ++asked;
  const typedBefore = typed;
  try {
    const next = (await transport.call({ method: "projects.folders", params: path === undefined ? {} : { path } }))
      .data;
    if (ask !== asked) return;
    listing = next;
    selected = select === undefined ? -1 : next.folders.findIndex((f) => f.name === select);
    // A path typed while the listing loads stays, with the field's focus.
    if (typed !== typedBefore) return;
    typed = next.path;
    await tick();
    // Typed into while the list was drawn: the same.
    if (ask !== asked || typed !== next.path) return;
    // An empty folder has no list: the path field takes focus instead.
    (list ?? field)?.focus();
    reveal();
  } catch (err) {
    if (ask !== asked) return;
    // `folderError` words `unavailable` for the project store; here the core's own reason says more.
    error = err instanceof CoreError && err.code === "unavailable" ? err.error.message : folderError(err, path);
  }
}

/**
 * Shows the dialog from `document.body`: the sidebar that owns it may be
 * hidden (Search or Git showing, or folded), and a modal inside a hidden
 * element would block the page without showing.
 */
function toBody(node: HTMLDialogElement): () => void {
  document.body.appendChild(node);
  node.showModal();
  return () => node.remove();
}

function up(): void {
  if (!listing?.parent) return;
  const name = listing.path.slice(listing.parent.length).replace(/^[\\/]/, "");
  void go(listing.parent, name);
}

function into(index: number): void {
  const folder = listing?.folders[index];
  if (listing && folder) void go(childPath(listing.path, folder.name));
}

async function open(): Promise<void> {
  if (target && (await opener.open(target))) onclose();
}

function goTyped(event: SubmitEvent): void {
  event.preventDefault();
  const path = typed.trim();
  if (path) void go(path);
}

function onListKeydown(event: KeyboardEvent): void {
  const count = listing?.folders.length ?? 0;
  const keys: Record<string, () => void> = {
    ArrowDown: () => (selected = Math.min(selected + 1, count - 1)),
    ArrowUp: () => (selected = Math.max(selected - 1, 0)),
    Home: () => (selected = 0),
    End: () => (selected = count - 1),
    ArrowRight: () => into(selected),
    ArrowLeft: up,
    Backspace: up,
    Enter: () => void open(),
    NumpadEnter: () => void open(),
  };
  const run = keys[event.code];
  if (!run) return;
  event.preventDefault();
  run();
  void tick().then(reveal);
}

/** Scrolls the selected folder into sight. */
function reveal(): void {
  list?.querySelector('[aria-selected="true"]')?.scrollIntoView?.({ block: "nearest" });
}
</script>

<dialog
  class="browser"
  aria-modal="true"
  aria-labelledby="folder-browser-title"
  data-testid="folder-browser"
  {@attach toBody}
  oncancel={(event) => {
    event.preventDefault();
    onclose();
  }}
>
  <h2 id="folder-browser-title">Choose a folder</h2>
  <form class="where" onsubmit={goTyped}>
    <button
      type="button"
      class="round"
      aria-label="Up one folder"
      title="Up one folder"
      disabled={!listing?.parent}
      onclick={up}><Icon name="chevron" /></button
    >
    <label class="visually-hidden" for="folder-browser-path">Folder path</label>
    <input id="folder-browser-path" bind:this={field} bind:value={typed} spellcheck="false" autocorrect="off" autocomplete="off" />
  </form>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if listing}
    {#if listing.folders.length === 0}
      <p class="empty">No folders here.</p>
    {:else}
      <ul
        role="listbox"
        aria-label="Folders in {listing.path}"
        tabindex="0"
        aria-activedescendant={selected >= 0 ? `folder-browser-option-${selected}` : undefined}
        bind:this={list}
        onkeydown={onListKeydown}
      >
        {#each listing.folders as folder, i (folder.name)}
          <!-- The list takes the keys; an option is the target of a click only. -->
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <li
            id="folder-browser-option-{i}"
            role="option"
            aria-selected={i === selected}
            onclick={() => (selected = i)}
            ondblclick={() => into(i)}
          >
            <Icon name={folder.git ? "branch" : "folder"} />
            <span class="name">{folder.name}</span>
            {#if folder.git}<span class="tag">Git</span>{/if}
          </li>
        {/each}
      </ul>
    {/if}
    {#if listing.truncated}<p class="empty">Only the first {listing.folders.length} folders are shown.</p>{/if}
  {/if}
  {#if opener.error}<p class="error" role="alert">{opener.error}</p>{/if}
  <div class="actions">
    <span class="target" data-testid="folder-target" title={target ?? undefined}>{target ?? ""}</span>
    <button type="button" class="quiet" onclick={onclose}>Cancel</button>
    <button type="button" class="primary" disabled={!target || opener.busy} onclick={() => void open()}
      >{opener.busy ? "Opening…" : "Open"}</button
    >
  </div>
</dialog>

<style>
  dialog {
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
    width: min(560px, calc(100vw - 48px));
    height: min(560px, calc(100vh - 48px));
    padding: var(--sp-5) var(--sp-6);
    color: var(--text);
    background: var(--s4);
    border: 0;
    border-radius: var(--r-lg);
    box-shadow: var(--card-shadow);
    /* Not the browser's overflow: auto: the title stays, only the list scrolls. */
    overflow: hidden;
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  dialog:not([open]) {
    display: none;
  }
  dialog::backdrop {
    background: var(--scrim);
  }
  h2 {
    margin: 0;
    font: var(--t-title3);
  }
  p {
    margin: 0;
  }
  .where {
    display: flex;
    gap: var(--sp-2);
  }
  .round {
    display: grid;
    place-items: center;
    flex: none;
    width: var(--ctl);
    height: var(--ctl);
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: var(--s3);
    color: var(--text);
  }
  /* The chevron points down; up one folder points up. */
  .round :global(svg) {
    transform: rotate(180deg);
  }
  .round:disabled {
    color: var(--text-3);
  }
  input {
    flex: 1;
    min-width: 0;
    height: var(--ctl);
    padding: 0 var(--sp-4);
    border: 0;
    border-radius: var(--r-control);
    background: var(--s3);
    color: inherit;
    font: 13px var(--mono);
  }
  ul {
    flex: 1;
    min-height: 0;
    margin: 0;
    padding: var(--sp-1) var(--sp-1) var(--scroll-end);
    overflow-y: auto;
    list-style: none;
    background: var(--s2);
    border-radius: var(--r-md);
  }
  li {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    height: var(--row);
    padding: 0 var(--sp-3);
    color: var(--text-2);
    border-radius: var(--r-sm);
    cursor: default;
  }
  li .name {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
  }
  li:hover {
    background: var(--s3);
  }
  li[aria-selected="true"] {
    background: var(--sel-focus);
  }
  .tag {
    font: var(--t-caption);
    color: var(--text-2);
  }
  .empty {
    flex: 1;
    color: var(--text-2);
  }
  .error {
    color: var(--danger);
  }
  .actions {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
  }
  .target {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-2);
    font: 13px var(--mono);
  }
  .actions button {
    height: var(--ctl);
    padding: 0 var(--sp-4);
    border: 0;
    border-radius: var(--r-control);
    font: inherit;
    font-weight: 500;
  }
  .quiet {
    background: transparent;
    color: var(--text-2);
  }
  .quiet:hover {
    background: var(--s3);
    color: var(--text);
  }
  .primary {
    background: var(--accent);
    color: var(--accent-ink);
  }
  .primary:disabled {
    opacity: 0.5;
  }
  button:focus-visible,
  ul:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  @media (forced-colors: active) {
    li[aria-selected="true"] {
      outline: 2px solid Highlight;
    }
    .actions button,
    .round,
    input {
      border: 1px solid ButtonText;
    }
  }
</style>
