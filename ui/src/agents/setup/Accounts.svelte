<script lang="ts">
// Claude accounts (personal, work, ...): each a Claude Code configuration
// folder with its own sign-in. Lists them with their sign-in state, offers
// the folders found on this computer and adds, renames and removes them.
import { tick, untrack } from "svelte";
import type { AccountState } from "../../lib/protocol";
import { CoreError } from "../../lib/transport";
import { settingsWindow } from "../../settings/window.svelte";
import { useOvra } from "../../shell/context";
import { accountStatus, accountsSummary, nameFromFolder } from "./account-texts";
import { setupAsks } from "./asks.svelte";
import { claudeAccounts, DEFAULT_ACCOUNT } from "./claude-accounts.svelte";
import { DEFAULT_FOLDER, FOLDER_HINT, SANDBOX_SIGN_IN } from "./claude-texts";
import { claudeSignIn, projectTerminal } from "./sign-in.svelte";

/** `quiet`: the setup card is one line; with one account and none found,
 * nothing shows until the person opens the card. */
let { quiet = false, plain = false }: { quiet?: boolean; plain?: boolean } = $props();
/** Buttons are small on the setup card, full size in Settings (`plain`). */
const sm = $derived(plain ? "" : " sm");

const { transport, workspace } = useOvra();
const accounts = claudeAccounts(transport);

let error = $state<string | null>(null);
let busy = $state(false);
let adding = $state(false);
let managing = $state(false);
let name = $state("");
let folder = $state("");
/** The account being renamed, and its new name. */
let renaming = $state<string | null>(null);
let newName = $state("");

const list = $derived(accounts.list);
/** The open project: its new tasks start with the default account. */
const project = $derived(workspace.project);
const found = $derived(accounts.overview?.found ?? []);
/** Folded to one line until the person manages them or adds one. */
const open = $derived(managing || adding);

// "Use another account…" from the palette: the form that adds one, focused.
$effect(() => {
  if (!setupAsks.account) return;
  untrack(() => {
    setupAsks.account = false;
    adding = true;
    void tick().then(() => document.getElementById("account-name")?.focus());
  });
});

$effect(() => {
  const project = workspace.project?.id ?? null;
  untrack(() => void run(() => accounts.ensure(project)));
});

function text(err: unknown): string {
  if (err instanceof CoreError) return err.error.message;
  return err instanceof Error ? err.message : String(err);
}

async function run(action: () => Promise<void>): Promise<boolean> {
  if (busy) return false;
  busy = true;
  error = null;
  try {
    await action();
    return true;
  } catch (err) {
    error = text(err);
    return false;
  } finally {
    busy = false;
  }
}

async function add(accountName: string, configDir: string): Promise<void> {
  const saved = await run(() =>
    accounts.save({ provider: "claude", id: "", name: accountName, config_dir: configDir }),
  );
  if (saved) {
    adding = false;
    name = "";
    folder = "";
  }
}

async function rename(state: AccountState): Promise<void> {
  if (await run(() => accounts.save({ ...state.account, name: newName }))) renaming = null;
}

// Sign in is one press: Ovra signs in for the sandbox, or Claude's own sign-in runs in a terminal of the
// open project, Settings closing so it shows. With no project open the command stays words to run.
const signInFlow = claudeSignIn(transport);
const terminal = $derived(projectTerminal(workspace, () => settingsWindow.close()));

/** Whether Sign in works for `state` here. */
function canSignIn(state: AccountState): boolean {
  return accountStatus(state).signIn === true && (terminal !== null || signInFlow.command(state.account.id) === null);
}

/** Why an account's last sign-in from here failed. */
const signInError = $derived(list.map((state) => signInFlow.error(state.account.id)).find((e) => e !== null) ?? null);

/** Accounts signed in with one press, while the list is folded. */
const toSignIn = $derived(list.filter(canSignIn));

function startRename(state: AccountState): void {
  renaming = state.account.id;
  newName = state.account.name;
}
</script>

{#snippet signInButton(state: AccountState)}
  <button
    class="btn primary{sm}"
    type="button"
    aria-disabled={signInFlow.account !== null}
    title={signInFlow.command(state.account.id) ?? SANDBOX_SIGN_IN}
    aria-label={`Sign in ${state.account.name}`}
    onclick={() => signInFlow.start(state.account.id, terminal ?? (() => {}))}
    >{signInFlow.waiting(state.account.id) ? "Waiting for sign-in…" : "Sign in"}</button
  >
{/snippet}

{#if !quiet || list.length > 1 || found.length > 0 || open}
<div class="accounts" data-testid="claude-accounts">
  {#if !open}
    {#if list.length > 1}
      <div class="row">
        <span class="detail" data-testid="claude-accounts-summary">Accounts: {accountsSummary(list)}</span>
        <button type="button" class="btn{sm} link" onclick={() => (managing = true)}>Manage</button>
      </div>
      {#each toSignIn as state (state.account.id)}
        <p class="found" data-testid="claude-account-sign-in">
          <span class="detail">{state.account.name}: {accountStatus(state).text}</span>
          {@render signInButton(state)}
        </p>
      {/each}
    {:else}
      <button type="button" class="btn{sm} link" onclick={() => (adding = true)}
        >Use another Claude account</button
      >
    {/if}
    {#each found as dir (dir)}
      <p class="found" data-testid="claude-account-found">
        <span class="detail">Account found <code>{dir}</code></span>
        <button class="btn{sm}" type="button" disabled={busy} onclick={() => void add(nameFromFolder(dir), dir)}
          >Add as {nameFromFolder(dir)}</button
        >
      </p>
    {/each}
    {#if error ?? signInError}
      <p class="error" role="alert">{error ?? signInError}</p>
    {/if}
  {:else}
  <div class="row">
    <h4 id="claude-accounts-heading">Claude accounts</h4>
    <span class="buttons">
      <button class="btn quiet{sm}" type="button" onclick={() => ((managing = false), (adding = false))}>Done</button>
    </span>
  </div>
  {#if list.length > 1}
    <p class="detail">New tasks start with the default account. A task can pick another under More.</p>
  {/if}
  <ul aria-labelledby="claude-accounts-heading">
    {#each list as state (state.account.id)}
      {@const status = accountStatus(state)}
      <li data-testid="claude-account">
        {#if renaming === state.account.id}
          <form
            class="inline"
            onsubmit={(event) => {
              event.preventDefault();
              void rename(state);
            }}
          >
            <label class="hidden" for="account-rename">New name</label>
            <input id="account-rename" bind:value={newName} autocomplete="off" />
            <button class="btn primary{sm}" type="submit" disabled={busy || !newName.trim()}>Save</button>
            <button class="btn quiet{sm}" type="button" onclick={() => (renaming = null)}>Cancel</button>
          </form>
        {:else}
          <div class="row">
            <strong
              >{state.account.name}{#if list.length > 1 && state.account.id === accounts.projectAccount}<span
                  class="badge"
                  data-testid="claude-account-default">Default</span
                >{/if}</strong
            >
            <span class="buttons">
              {#if state.account.id !== accounts.projectAccount}
                <button
                  type="button"
                  class="btn{sm} link"
                  disabled={busy}
                  title="New tasks in every project start with this account"
                  onclick={() => void run(() => accounts.makeDefault(state.account.id, project?.id ?? null))}
                  >Make default</button
                >
              {/if}
              <button type="button" class="btn{sm} link" onclick={() => startRename(state)}>Rename</button>
              {#if state.account.id !== DEFAULT_ACCOUNT}
                <button
                  type="button"
                  class="btn danger{sm} link"
                  disabled={busy}
                  aria-label={`Remove ${state.account.name}`}
                  onclick={() => void run(() => accounts.remove(state.account.id))}>Remove</button
                >
              {/if}
            </span>
          </div>
        {/if}
        <span class="detail">{state.account.config_dir ?? DEFAULT_FOLDER}</span>
        <span class:problem={!status.ok} class="detail" data-testid="claude-account-status">{status.text}</span>
        {#if status.command && !canSignIn(state)}
          <span class="detail">Run this in a terminal:</span>
          <code>{status.command}</code>
        {/if}
        {#if canSignIn(state)}
          <span>{@render signInButton(state)}</span>
        {/if}
      </li>
    {/each}
  </ul>
  {#each found as dir (dir)}
    <p class="found" data-testid="claude-account-found">
      <span class="detail">Found {dir}</span>
      <button class="btn{sm}" type="button" disabled={busy} onclick={() => void add(nameFromFolder(dir), dir)}
        >Add as {nameFromFolder(dir)}</button
      >
    </p>
  {/each}
  {#if error ?? signInError}
    <p class="error" role="alert">{error ?? signInError}</p>
  {/if}
  {#if adding}
    <form
      onsubmit={(event) => {
        event.preventDefault();
        void add(name, folder);
      }}
    >
      <label for="account-name">Name</label>
      <input id="account-name" bind:value={name} autocomplete="off" placeholder="Work" />
      <label for="account-folder">Configuration folder</label>
      <input
        id="account-folder"
        bind:value={folder}
        spellcheck="false" autocorrect="off"
        autocomplete="off"
        placeholder="/Users/you/.claude-work"
        aria-describedby="account-folder-hint"
      />
      <span class="detail" id="account-folder-hint"
        >{FOLDER_HINT}</span
      >
      <div class="row end">
        <button class="btn quiet{sm}" type="button" onclick={() => (adding = false)}>Cancel</button>
        <button class="btn primary{sm}" type="submit" disabled={busy || !name.trim() || !folder.trim()}>Add account</button>
      </div>
    </form>
  {:else}
    <button type="button" class="btn{sm} link" onclick={() => (adding = true)}>Add an account</button>
  {/if}
  {/if}
</div>
{/if}

<style>
  .accounts {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    font-size: var(--fs-ui);
  }
  h4 {
    margin: 0;
    font-size: var(--fs-ui);
    font-weight: 600;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  li {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: var(--sp-2);
    background: var(--s3);
    border-radius: var(--radius-sm);
  }
  .badge {
    margin-left: var(--sp-2);
    padding: 0 var(--sp-2);
    font: var(--t-caption);
    color: var(--accent);
    border: 1px solid currentColor;
    border-radius: var(--r-pill);
  }
  strong {
    font-weight: 500;
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-2);
  }
  .row.end {
    justify-content: flex-end;
  }
  .buttons {
    display: flex;
    gap: var(--btn-gap);
  }
  p {
    margin: 0;
  }
  .found {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-2);
    padding: var(--sp-2) var(--sp-3);
    background: var(--s2);
    border-radius: var(--radius);
  }
  .detail,
  label {
    color: var(--text-2);
    overflow-wrap: anywhere;
  }
  .detail.problem {
    color: var(--warn);
  }
  code {
    font-size: 13px;
    user-select: all;
    overflow-wrap: anywhere;
  }
  form {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  form.inline {
    flex-direction: row;
    gap: var(--btn-gap);
    align-items: center;
  }
  form.inline input {
    flex: 1;
    min-width: 0;
  }
  .hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
  input {
    height: var(--ctl);
    padding: 0 var(--sp-3);
    font: inherit;
    color: var(--text);
    background: var(--s3);
    border: none;
    border-radius: var(--r-control);
  }
  button {
    height: 28px;
    padding: 0 var(--sp-3);
    font: inherit;
    color: var(--text-2);
    background: none;
    border: none;
    border-radius: var(--radius-sm);
    cursor: pointer;
  }
  button:hover:not(:disabled) {
    color: var(--text);
    background: var(--s3);
  }
  .found button {
    flex: none;
    color: var(--text);
    background: var(--s3);
  }
  button.link {
    align-self: flex-start;
    padding: 0 var(--sp-1);
  }
  button:not(.btn):disabled {
    opacity: 0.5;
    cursor: default;
  }
  .error {
    color: var(--danger);
  }
  @media (forced-colors: active) {
    input,
    .found {
      border: 1px solid CanvasText;
    }
  }
</style>

