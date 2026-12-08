<script lang="ts">
// Onboarding: is the user's Claude installed, supported and signed in? Says
// how to fix it when not, and lets the user choose the executable's path.
// Once the account new tasks start with is ready the card goes (an API key
// in the environment still warns); `open` shows it again, from the start
// form's Claude button.
import { tick, untrack } from "svelte";
import type { AgentSetup } from "../../lib/protocol";
import { CoreError } from "../../lib/transport";
import { settingsWindow } from "../../settings/window.svelte";
import { useOvra } from "../../shell/context";
import { providers } from "../providers.svelte";
import Accounts from "./Accounts.svelte";
import { setupAsks } from "./asks.svelte";
import { claudeAccounts, DEFAULT_ACCOUNT } from "./claude-accounts.svelte";
import { advice, billingText, FIXED_OUTSIDE, installPlan, paidShort, RECHECK_MS, SETUP_DOCS } from "./claude-texts";
import { claudeSignIn, projectTerminal } from "./sign-in.svelte";

/** `plain`: a section of Settings > Agents' card, not a card of its own, with full-size buttons. */
let { open = false, plain = false }: { open?: boolean; plain?: boolean } = $props();
/** Buttons are small on the card, full size in Settings. */
const sm = $derived(plain ? "" : " sm");

const { transport, workspace } = useOvra();
const accounts = claudeAccounts(transport);
const names = providers(transport);

let setup = $state<AgentSetup | null>(null);
let error = $state<string | null>(null);
// A path the core refused (no file there, say), shown under the field.
let pathError = $state<string | null>(null);
let busy = $state(false);
/** The first check has not answered yet: a quiet line holds the card's place. */
let first = $state(true);
let editing = $state(false);
let path = $state("");

const tip = $derived(setup ? advice(setup, names.name()) : null);
const plan = $derived(installPlan(setup?.install));
const ready = $derived(setup?.state.state === "ready");
const compact = $derived(ready && !editing);
const billing = $derived(setup && ready ? billingText(setup) : null);
const paid = $derived(setup && ready ? paidShort(setup) : null);
/** The account new tasks start with can run them; with several, the picker's, not the default one. */
const usable = $derived.by(() => {
  const chosen = accounts.list.length > 1 ? accounts.state(accounts.preferred) : undefined;
  return chosen ? chosen.setup.state.state === "ready" : ready;
});
/** Nothing to do: no card, only an API key warning. Also while the first check runs. */
const hidden = $derived(!open && !editing && (first || usable));

$effect(() => {
  untrack(() => void check());
});

// Installing or signing in happens in a terminal: the card checks again by
// itself while it is shown, so it turns ready without a click.
const waiting = $derived(!hidden && !editing && FIXED_OUTSIDE.includes(setup?.state.state ?? ""));
$effect(() => {
  if (!waiting) return;
  const timer = setInterval(() => {
    if (document.visibilityState !== "hidden") void check();
  }, RECHECK_MS);
  return () => clearInterval(timer);
});

// Signed out: Sign in runs Claude's own sign-in in a terminal of the open project, Settings closing so it shows.
const signInFlow = claudeSignIn(transport);
const terminal = $derived(projectTerminal(workspace, () => settingsWindow.close()));
const inTerminal = $derived(setup?.state.state === "signed_out" && terminal !== null);

/** The command last copied, for its button's "Copied". */
let copied = $state<string | null>(null);

function copy(command: string): void {
  navigator.clipboard
    ?.writeText(command)
    .then(() => (copied = command))
    .catch(() => (copied = null));
}

// "Set path to claude…" from the palette: the path field, focused.
$effect(() => {
  if (!setupAsks.path) return;
  untrack(() => {
    setupAsks.path = false;
    editing = true;
    void tick().then(() => document.getElementById("claude-path")?.focus());
  });
});

function text(err: unknown): string {
  if (err instanceof CoreError) return err.error.message;
  return err instanceof Error ? err.message : String(err);
}

async function run(
  action: () => Promise<AgentSetup>,
  onError = (message: string): void => {
    error = message;
  },
): Promise<void> {
  if (busy) return;
  busy = true;
  error = null;
  pathError = null;
  try {
    setup = await action();
    path = setup.path ?? "";
    // Installed or signed in from a terminal: the accounts (and the task field they gate) catch up.
    const known = accounts.state(DEFAULT_ACCOUNT)?.setup.state.state;
    if (known !== undefined && known !== setup.state.state) void accounts.load().catch(() => undefined);
  } catch (err) {
    onError(text(err));
  } finally {
    busy = false;
    first = false;
  }
}

function check(): Promise<void> {
  return run(async () => (await transport.call({ method: "agents.setup", params: { agent: "claude" } })).data);
}

/** What the last Check again found, said politely: the card may go when it is ready. */
let said = $state("");

async function checkAgain(): Promise<void> {
  if (busy) return;
  said = "";
  // One Check again for the card and its accounts.
  await Promise.all([check(), accounts.load().catch(() => undefined)]);
  said = error ? `Could not check ${names.name()}` : (tip?.title ?? "");
}

/** Pressed Sign in: claude signs in for the sandbox in the browser; the card waits, then checks again. */
let signingIn = $state(false);

async function signIn(): Promise<void> {
  if (busy) return;
  signingIn = true;
  await run(async () => {
    await accounts.signIn(DEFAULT_ACCOUNT);
    return (await transport.call({ method: "agents.setup", params: { agent: "claude" } })).data;
  });
  signingIn = false;
}

function savePath(value: string | null): Promise<void> {
  return run(
    async () => {
      const saved = await transport.call({ method: "agents.set_path", params: { agent: "claude", path: value } });
      if (saved.data.state.state === "ready") editing = false;
      return saved.data;
    },
    (message) => {
      if (value === null) error = message;
      else pathError = message;
    },
  );
}

function openDocs(): void {
  transport.call({ method: "open.url", params: { url: SETUP_DOCS } }).catch((err: unknown) => (error = text(err)));
}
</script>

<p class="sr-only" aria-live="polite" data-testid="claude-check-said">{said}</p>
{#if hidden}
  {#if billing?.warning}
    <p class="warning alone" role="note" data-testid="claude-api-key">{billing.warning}</p>
  {/if}
{:else}
<section
  class="setup"
  class:problem={setup && !ready}
  class:plain
  aria-labelledby="claude-setup-heading"
  aria-busy={first}
  data-testid="claude-setup"
>
  {#if first}
    <!-- The check usually answers within a moment: one quiet line, as tall
         as the ready card's, instead of a status and links that flash. -->
    <div class="row">
      <h3 id="claude-setup-heading" class="pending">{names.name()}</h3>
    </div>
  {:else if compact}
    <div class="row">
      <div class="line">
        <h3 id="claude-setup-heading">{tip?.title}</h3>
        {#if paid}<span class="detail" data-testid="claude-billing"> · {paid}</span>{/if}
      </div>
      <button type="button" class="btn quiet sm link" onclick={() => (editing = true)}>Change</button>
    </div>
  {:else}
    <div class="row">
      <h3 id="claude-setup-heading">{tip?.title ?? `Could not check ${names.name()}`}</h3>
      <!-- Stays focusable while it checks (aria-disabled, not disabled), so focus is still here after. -->
      {#if tip?.signIn}
        <button class="btn primary{sm}" type="button" aria-disabled={busy} onclick={() => void signIn()}
          >{signingIn ? "Signing in…" : "Sign in"}</button
        >
      {:else if inTerminal}
        <button
          class="btn primary{sm}"
          type="button"
          title={tip?.command}
          aria-disabled={signInFlow.account !== null}
          onclick={() => {
            if (terminal) signInFlow.start(DEFAULT_ACCOUNT, terminal, () => void check());
          }}>{signInFlow.waiting(DEFAULT_ACCOUNT) ? "Waiting for sign-in…" : "Sign in"}</button
        >
      {:else}
        <button
          class="btn{sm}"
          type="button"
          class:primary={!tip?.findAutomatically}
          aria-disabled={busy}
          onclick={() => void checkAgain()}>{busy ? "Checking…" : "Check again"}</button
        >
      {/if}
    </div>
  {/if}
  {#if tip && !compact}
    {#if tip.detail && !tip.install}
      <details class="how">
        <summary>How to fix</summary>
        <p class="detail">{tip.detail}</p>
      </details>
    {/if}
    {#if tip.command && !inTerminal}
      <p class="command"><code>{tip.command}</code></p>
    {/if}
    {#if tip.install}
      <ol class="steps">
        {#each plan.steps as step, i (step)}
          <li>
            {step}
            {#if i === 1}
              <ul class="install" aria-label={plan.commands.length > 1 ? "Install commands" : "Install command"}>
                {#each plan.commands as option (option.command)}
                  <li>
                    {#if option.label}<span>{option.label}</span>{/if}
                    <span class="copyable"
                      ><code>{option.command}</code><button
                        type="button"
                        class="btn quiet sm"
                        aria-label={option.label ? `Copy the ${option.label} command` : "Copy the install command"}
                        onclick={() => copy(option.command)}>{copied === option.command ? "Copied" : "Copy"}</button
                      ></span
                    >
                  </li>
                {/each}
              </ul>
            {/if}
          </li>
        {/each}
      </ol>
      {#if tip.detail}<p class="detail">{tip.detail}</p>{/if}
      <button type="button" class="btn{sm} link" onclick={openDocs}>Installation guide</button>
    {/if}
    {#if waiting}
      <p class="detail" data-testid="claude-rechecks">Ovra checks again by itself.</p>
    {/if}
    {#if setup?.executable && setup.state.state !== "not_found"}
      <p class="detail" data-testid="claude-executable">Using {setup.executable}</p>
    {/if}
    {#if billing?.paid}
      <p class="detail" data-testid="claude-billing">{billing.paid}</p>
    {/if}
  {/if}
  {#if billing?.warning}
    <p class="warning" role="note" data-testid="claude-api-key">{billing.warning}</p>
  {/if}
  {#if error}
    <p class="error" role="alert">{error}</p>
  {/if}
  {#if tip?.findAutomatically && !editing}
    <div class="row start">
      <button type="button" class="btn primary" disabled={busy} onclick={() => savePath(null)}>Find automatically</button>
      <button type="button" class="btn{sm} link" onclick={() => (editing = true)}>Choose another path</button>
    </div>
  {:else if editing}
    <form
      onsubmit={(event) => {
        event.preventDefault();
        void savePath(path.trim() || null);
      }}
    >
      <label for="claude-path">Path to claude</label>
      <input
        id="claude-path"
        bind:value={path}
        spellcheck="false" autocorrect="off"
        autocomplete="off"
        aria-invalid={pathError !== null}
        aria-describedby={pathError ? "claude-path-error" : undefined}
        placeholder="Empty: search PATH and the usual install folders"
      />
      {#if pathError}
        <p class="error" id="claude-path-error" role="alert" data-testid="claude-path-error">{pathError}</p>
      {/if}
      <div class="row">
        <button type="button" class="btn quiet{sm} link" onclick={() => ((editing = false), (pathError = null))}>Cancel</button>
        <span class="actions">
          {#if setup?.path}
            <button class="btn{sm}" type="button" disabled={busy} onclick={() => savePath(null)}>Find automatically</button>
          {/if}
          <button class="btn primary{sm}" type="submit" disabled={busy}>Save path</button>
        </span>
      </div>
    </form>
  {:else if setup && !ready}
    <button type="button" class="btn{sm} link" onclick={() => (editing = true)}>Choose a path</button>
  {/if}
  {#if !first}<Accounts quiet={compact} {plain} />{/if}
</section>
{/if}

<style>
  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .setup {
    padding: var(--sp-3);
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    font-size: var(--fs-ui);
    background: var(--s2);
    border-radius: var(--radius);
  }
  /* In Settings: a section of the card around it, on its left edge. */
  .setup.plain {
    padding: 0;
    gap: var(--sp-2);
    background: none;
  }
  .plain h3 {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    font: var(--t-headline);
  }
  /* Something to do: a small amber dot, as for the other agents, not a coloured title. */
  .plain.problem h3 {
    color: var(--text);
  }
  .plain.problem h3::after {
    content: "";
    width: 8px;
    height: 8px;
    background: var(--warn);
    border-radius: 50%;
  }
  /* Ready: one quiet line, no card. */
  .setup:not(.problem) {
    padding: var(--sp-1) var(--sp-2);
    background: none;
  }
  h3 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
  }
  .problem h3 {
    color: var(--warn);
  }
  .line h3 {
    display: inline;
    font-size: 13px;
    font-weight: 500;
    color: var(--text-2);
  }
  h3.pending {
    font-weight: 400;
    color: var(--text-2);
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-2);
  }
  .row.start {
    justify-content: flex-start;
  }
  .actions {
    display: flex;
    gap: var(--btn-gap);
  }
  p,
  ul {
    margin: 0;
  }
  .detail,
  label,
  .install span,
  summary {
    color: var(--text-2);
    overflow-wrap: anywhere;
  }
  summary {
    width: fit-content;
    cursor: pointer;
  }
  .install {
    list-style: none;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  .install li {
    display: flex;
    flex-direction: column;
  }
  .steps {
    margin: 0;
    padding-left: var(--sp-5);
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  .steps .install {
    margin-top: var(--sp-2);
  }
  .copyable {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
  }
  .copyable code {
    flex: 1;
    min-width: 0;
  }
  code {
    padding: var(--sp-1) var(--sp-2);
    font: 13px / 20px var(--mono);
    background: var(--s3);
    border-radius: var(--radius-sm);
    user-select: all;
    overflow-wrap: anywhere;
  }
  form {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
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
  input[aria-invalid="true"] {
    box-shadow: inset 0 0 0 1px var(--danger);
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
  .warning.alone {
    margin: 0;
    padding: var(--sp-1) var(--sp-2);
    font-size: 13px;
  }
  .warning {
    /* Who pays is what this card must get right (ADR 0006): it stands out. */
    font-weight: 600;
    color: var(--warn);
  }
  @media (forced-colors: active) {
    .setup.problem {
      border: 2px solid Highlight;
    }
  }
</style>

