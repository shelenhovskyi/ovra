<script lang="ts">
// Start screen: one button to choose a folder (the system's dialog, or Ovra's
// folder browser where there is none), one to start a new project (a new
// folder with git, in the home folder unless changed), one to clone a
// repository from its address into a new folder there, the known projects
// most recently opened first, and, tucked away, a field to type a folder's path. In the
// app a folder dropped onto the window opens too (Tree).
import { tick } from "svelte";
import { formatShortcut, inBrowserTab, isApple, liveKeys } from "../keys/shortcut";
import type { Project } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import Icon from "../shell/Icon.svelte";
import { type FolderOpener, folderError } from "./folder-opener.svelte";
import { cloneStageText, openedAgo, repoFolder, shortPath } from "./start";

/** `bare`: a step of the board's first run, which has its own title: no header, no outer padding. */
let { transport, opener, bare = false }: { transport: Transport; opener: FolderOpener; bare?: boolean } = $props();

let projects = $state<Project[] | null>(null);
let loadError = $state<string | null>(null);
let root = $state("");
let focused = $state(0);
/** The path field is shown: the person asked for it. */
let typing = $state(false);
let input = $state<HTMLInputElement>();
let pickButton = $state<HTMLButtonElement>();
let list = $state<HTMLUListElement>();
/** The new-project form is shown, with the name typed and the folder it goes in. */
let creating = $state(false);
let newName = $state("");
let parent = $state("");
let nameField = $state<HTMLInputElement>();
let newButton = $state<HTMLButtonElement>();
/** The clone form is shown: the address, the folder name it suggests (until edited) and where it goes. */
let cloneOpen = $state(false);
let cloneUrl = $state("");
let cloneName = $state("");
let nameEdited = $state(false);
let urlField = $state<HTMLInputElement>();
let cloneButton = $state<HTMLButtonElement>();

const KEYS = ["ArrowDown", "ArrowUp", "Home", "End"];
const error = $derived(opener.error ?? loadError);
const pickKeys = formatShortcut(liveKeys("Mod+O", inBrowserTab()), isApple());
const now = Date.now();

function load(): void {
  transport
    .call({ method: "projects.list" })
    .then((r) => {
      projects = r.data;
      loadError = null;
    })
    .catch((err: unknown) => {
      loadError = folderError(err);
    });
}

$effect(() => {
  load();
  // Load again when the core comes back after a lost connection.
  let wasClosed = false;
  return transport.onStatus?.((status) => {
    if (status === "closed") wasClosed = true;
    else if (status === "open" && wasClosed) {
      wasClosed = false;
      load();
    }
  });
});

$effect(() => {
  if (projects?.length === 0) pickButton?.focus();
  // The list loaded with focus nowhere (a fresh window): the first project takes it, so Enter opens it.
  else if (projects?.length && (!document.activeElement || document.activeElement === document.body))
    list?.querySelector<HTMLButtonElement>("button")?.focus();
});

function open(project: Project): void {
  loadError = null;
  void opener.openKnown(project);
}

async function showField(): Promise<void> {
  typing = true;
  await tick();
  input?.focus();
}

async function startNew(): Promise<void> {
  creating = true;
  cloneOpen = false;
  typing = false;
  opener.error = null;
  await tick();
  nameField?.focus();
  await homeParent();
}

/** Where a new or cloned project goes: the home folder, as the core sees it, until changed. */
async function homeParent(): Promise<void> {
  if (parent) return;
  const home = await transport
    .call({ method: "projects.folders", params: {} })
    .then((r) => r.data.path)
    .catch(() => "");
  // A folder typed or picked while the core answered stays.
  if (!parent) parent = home;
}

async function startClone(): Promise<void> {
  cloneOpen = true;
  creating = false;
  typing = false;
  opener.error = null;
  await tick();
  urlField?.focus();
  await homeParent();
}

/** Closes the clone form, focus back on Clone; a running clone stays (Stop ends it). */
async function cancelClone(e?: KeyboardEvent): Promise<void> {
  e?.preventDefault();
  e?.stopPropagation();
  if (opener.cloning) return;
  cloneOpen = false;
  opener.error = null;
  await tick();
  cloneButton?.focus();
}

function urlEdited(): void {
  edited();
  if (!nameEdited) cloneName = repoFolder(cloneUrl);
}

async function clone(e: SubmitEvent): Promise<void> {
  e.preventDefault();
  if (await opener.clone(cloneUrl, parent.trim(), cloneName)) {
    cloneUrl = "";
    cloneName = "";
    nameEdited = false;
  } else if (!opener.error) urlField?.focus();
}

/** Closes the New project form and hands focus back to the button that opened it. */
async function cancelNew(e?: KeyboardEvent): Promise<void> {
  e?.preventDefault();
  e?.stopPropagation();
  creating = false;
  opener.error = null;
  await tick();
  newButton?.focus();
}

async function changeParent(): Promise<void> {
  const picked = await transport.pickFolder?.().catch(() => null);
  if (picked) parent = picked;
}

async function create(e: SubmitEvent): Promise<void> {
  e.preventDefault();
  if (await opener.create(parent.trim(), newName)) newName = "";
  else nameField?.focus();
}

async function add(e: SubmitEvent): Promise<void> {
  e.preventDefault();
  const path = root.trim();
  if (!path) return;
  if (await opener.open(path)) root = "";
}

function edited(): void {
  opener.error = null;
  loadError = null;
}

function move(e: KeyboardEvent): void {
  if (!projects?.length || !KEYS.includes(e.key)) return;
  e.preventDefault();
  const last = projects.length - 1;
  if (e.key === "ArrowDown") focused = Math.min(focused + 1, last);
  else if (e.key === "ArrowUp") focused = Math.max(focused - 1, 0);
  else focused = e.key === "Home" ? 0 : last;
  list?.querySelectorAll<HTMLButtonElement>("button")[focused]?.focus();
}
</script>

<section class="start" class:bare data-testid="project-list" aria-busy={projects === null}>
  <!-- The title stays; what is under it scrolls in a short window. -->
  <header hidden={bare}>
    <h2>Open a project</h2>
    <p class="lead">
      {projects?.length === 0
        ? "Choose the folder with your code, or start a new one."
        : "Choose a folder, or pick up where you left off."}
    </p>
  </header>
  <div class="rest">
  <div class="choose">
    <button type="button" class="btn primary lg pick" data-pick bind:this={pickButton} disabled={opener.busy} title={pickKeys ? `Choose folder (${pickKeys})` : undefined} onclick={() => void opener.pick()}>
      <Icon name="folder" />Choose folder…
    </button>
    <button type="button" class="btn lg" bind:this={newButton} disabled={opener.busy} onclick={() => void startNew()} data-testid="new-project"
      ><Icon name="plus" />New project…</button
    >
    <button type="button" class="btn lg" bind:this={cloneButton} disabled={opener.busy} onclick={() => void startClone()} data-testid="clone-project"
      ><Icon name="branch" />Clone…</button
    >
    {#if opener.native}<span class="muted">or drop one here</span>{/if}
  </div>
  {#if creating}
    <!-- Name, then where it goes, then Create: the folder is in sight before the button. Escape cancels. -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <form class="new" onsubmit={create} onkeydown={(e) => e.code === "Escape" && void cancelNew(e)} aria-label="New project">
      <label for="new-project-name">Name</label>
      <div class="row">
        <input
          id="new-project-name"
          bind:this={nameField}
          bind:value={newName}
          oninput={edited}
          placeholder="my-app"
          spellcheck="false" autocorrect="off"
          autocomplete="off"
          aria-invalid={error ? "true" : undefined}
          aria-describedby={error ? "new-project-error" : "new-project-where"}
        />
      </div>
      {#if opener.native}
        <p id="new-project-where" class="muted hint">
          {parent ? `In ${shortPath(parent)}` : "Choose where it goes."}
          <button type="button" class="btn quiet sm link" onclick={() => void changeParent()}
            >{parent ? "Change…" : "Choose…"}</button
          >
        </p>
      {:else}
        <label for="new-project-parent" class="muted hint" id="new-project-where">In folder</label>
        <input id="new-project-parent" bind:value={parent} spellcheck="false" autocorrect="off" autocomplete="off" />
      {/if}
      {#if error}
        <p id="new-project-error" class="error" role="alert">{error}</p>
      {/if}
      <div class="row actions">
        <button type="submit" class="btn primary" disabled={opener.busy || !parent}
          >{opener.busy ? "Creating…" : "Create"}</button
        >
        <button type="button" class="btn quiet" onclick={() => void cancelNew()}>Cancel</button>
      </div>
      <p class="muted hint">Ovra sets up git in it, so changes can be reviewed and undone.</p>
    </form>
  {/if}
  {#if cloneOpen}
    <!-- Address, then the folder name it suggests, then where it goes, then Clone. Escape cancels. -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <form class="new" onsubmit={clone} onkeydown={(e) => e.code === "Escape" && void cancelClone(e)} aria-label="Clone a repository">
      <label for="clone-url">Repository address</label>
      <input
        id="clone-url"
        class="wide"
        bind:this={urlField}
        bind:value={cloneUrl}
        oninput={urlEdited}
        readonly={opener.cloning !== null}
        placeholder="https://github.com/owner/repo"
        spellcheck="false" autocorrect="off"
        autocomplete="off"
        aria-invalid={error ? "true" : undefined}
        aria-describedby={error ? "clone-error" : "clone-hint"}
      />
      <label for="clone-name" class="hint">Name</label>
      <input
        id="clone-name"
        class="wide"
        bind:value={cloneName}
        oninput={() => {
          nameEdited = true;
          edited();
        }}
        readonly={opener.cloning !== null}
        spellcheck="false" autocorrect="off"
        autocomplete="off"
      />
      {#if opener.native}
        <p class="muted hint">
          {parent ? `In ${shortPath(parent)}` : "Choose where it goes."}
          <button type="button" class="btn quiet sm link" disabled={opener.busy} onclick={() => void changeParent()}
            >{parent ? "Change…" : "Choose…"}</button
          >
        </p>
      {:else}
        <label for="clone-parent" class="muted hint">In folder</label>
        <input id="clone-parent" class="wide" bind:value={parent} readonly={opener.cloning !== null} spellcheck="false" autocorrect="off" autocomplete="off" />
      {/if}
      {#if opener.cloning}
        {@const counted = opener.cloning.stage !== "connecting"}
        <div class="progress" data-testid="clone-progress">
          <span>{cloneStageText(opener.cloning.stage)}{counted ? ` · ${opener.cloning.percent}%` : ""}</span>
          <div
            class="bar"
            role="progressbar"
            aria-label={cloneStageText(opener.cloning.stage)}
            aria-valuemin="0"
            aria-valuemax="100"
            aria-valuenow={counted ? opener.cloning.percent : undefined}
          >
            <span style:width="{counted ? opener.cloning.percent : 0}%"></span>
          </div>
        </div>
      {/if}
      {#if error}
        <p id="clone-error" class="error" role="alert">{error}</p>
      {/if}
      <div class="row actions">
        {#if opener.cloning}
          <button type="button" class="btn" disabled={opener.cloning.id === null} onclick={() => void opener.cancelClone()}
            >Stop</button
          >
        {:else}
          <button type="submit" class="btn primary" disabled={opener.busy || !parent}>Clone</button>
          <button type="button" class="btn quiet" onclick={() => void cancelClone()}>Cancel</button>
        {/if}
      </div>
      <p id="clone-hint" class="muted hint">Uses your git sign-in. Its agent settings stay off until you trust it.</p>
    </form>
  {/if}
  {#if error && !typing && !creating && !cloneOpen && !opener.browsing}<p class="error" role="alert">{error}</p>{/if}
  {#if projects?.length}
    <h3 id="recent">Recent</h3>
    <!-- Arrow keys bubble up from the project buttons. -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <ul aria-labelledby="recent" bind:this={list} onkeydown={move}>
      {#each projects as project, i (project.id)}
        <li>
          <button
            type="button"
            tabindex={i === focused ? 0 : -1}
            onfocus={() => (focused = i)}
            onclick={() => open(project)}
            title={project.root}
          >
            <span class="initial" aria-hidden="true">{project.name.slice(0, 1).toUpperCase()}</span>
            <span class="text">
              <span class="name">{project.name}</span>
              <span class="path">{shortPath(project.root)}</span>
            </span>
            <span class="when">{openedAgo(project.last_opened_ms, now)}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
  {#if typing}
    <form onsubmit={add}>
      <label for="project-root">Folder path</label>
      <div class="row">
        <input
          id="project-root"
          bind:this={input}
          bind:value={root}
          oninput={edited}
          spellcheck="false" autocorrect="off"
          autocomplete="off"
          aria-invalid={error ? "true" : undefined}
          aria-describedby={error ? "project-root-error" : "project-root-hint"}
        />
        <button type="submit" class="btn primary" disabled={opener.busy}>{opener.busy ? "Opening…" : "Open"}</button>
      </div>
      <!-- The error replaces the hint rather than repeating it. -->
      {#if error}
        <p id="project-root-error" class="error" role="alert">{error}</p>
      {:else}
        <p id="project-root-hint" class="muted hint">Full path, like ~/my-app or /home/you/my-app</p>
      {/if}
    </form>
  {:else if !creating && !cloneOpen}
    <button type="button" class="btn quiet sm link" onclick={() => void showField()}>Type a path instead</button>
  {/if}
  </div>
</section>

<style>
  /* One column of about 560 px, set in from the window's edge as in the mockup. */
  .start {
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    height: 100%;
    max-width: 560px;
    padding: var(--sp-16) var(--sp-8) 0 var(--sp-16);
  }
  header {
    flex: none;
  }
  .bare {
    height: auto;
    max-width: none;
    padding: 0;
  }
  .bare .rest {
    padding-bottom: 0;
    overflow: visible;
  }
  .rest {
    flex: 1;
    min-height: 0;
    /* Room for focus rings and the list's -8 px edge. */
    margin: 0 calc(-1 * var(--sp-2));
    padding: 0 var(--sp-2) var(--scroll-end);
    overflow-y: auto;
  }
  h2 {
    margin: 0 0 var(--sp-2);
    font-size: 24px;
    font-weight: 600;
  }
  .lead {
    margin: 0 0 var(--sp-8);
    color: var(--text-2);
  }
  h3 {
    margin: 0 0 var(--sp-2);
    font-size: var(--fs-ui);
    font-weight: 500;
    color: var(--text-2);
  }
  ul {
    list-style: none;
    margin: 0 0 var(--sp-6) calc(-1 * var(--sp-2));
    padding: 0;
  }
  li button {
    display: grid;
    grid-template-columns: 32px minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--sp-3);
    width: 100%;
    padding: var(--sp-2);
    border: 0;
    border-radius: var(--radius);
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  li button:hover {
    background: var(--s3);
  }
  .initial {
    display: grid;
    place-items: center;
    width: var(--ctl-lg);
    height: var(--ctl-lg);
    font-size: var(--fs-ui);
    font-weight: 600;
    color: var(--text-2);
    background: var(--s3);
    border-radius: var(--r-control);
  }
  .text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .name {
    font-weight: 500;
  }
  .path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-2);
    font: 13px var(--mono);
  }
  .when {
    font-size: var(--fs-ui);
    color: var(--text-2);
    white-space: nowrap;
  }
  .choose {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    margin-bottom: var(--sp-8);
  }
  /* The one primary action: the kit's primary, a size up (lg). */
  /* An outline, not a tint: the key keeps the button's own contrast. */
  .link {
    margin-left: calc(-1 * var(--sp-3));
  }
  label {
    display: block;
    margin-bottom: var(--sp-2);
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
  .row {
    display: flex;
    gap: var(--btn-gap);
  }
  .new {
    margin: 0 0 var(--sp-6);
  }
  .new #new-project-name {
    font: var(--t-body);
  }
  .new input#new-project-parent,
  .new input.wide {
    display: block;
    width: 100%;
    box-sizing: border-box;
  }
  .progress {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    margin-top: var(--sp-3);
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .bar {
    height: 4px;
    border-radius: 2px;
    background: var(--s3);
    overflow: hidden;
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
    transition: width var(--dur-2) ease-out;
  }
  @media (forced-colors: active) {
    .bar {
      border: 1px solid CanvasText;
    }
    .bar span {
      background: Highlight;
    }
  }
  .new label.hint {
    margin: var(--sp-3) 0 var(--sp-2);
  }
  .new .actions {
    margin-top: var(--sp-3);
  }
  input {
    flex: 1;
    min-width: 0;
    padding: var(--sp-2) var(--sp-3);
    border: 1px solid transparent;
    border-radius: var(--r-control);
    background: var(--s3);
    color: inherit;
    font: 13px var(--mono);
  }
  input[aria-invalid="true"] {
    border-color: var(--danger);
  }
  form button:disabled,
  .pick:disabled {
    cursor: progress;
  }
  .muted {
    color: var(--text-2);
  }
  .hint {
    margin: var(--sp-2) 0 0;
    font-size: var(--fs-ui);
  }
  .error {
    margin: var(--sp-2) 0 0;
    font-size: var(--fs-ui);
    color: var(--danger);
  }
  .choose + .error {
    margin: calc(-1 * var(--sp-5)) 0 var(--sp-6);
  }

  @media (forced-colors: active) {
    input {
      border: 1px solid ButtonText;
    }
  }
</style>
