<script lang="ts">
// Claude in plain facts, for Settings > Agents and the start screen: when
// Claude is ready, who pays, the version and the program that runs, with
// quiet ways to check again or choose another path; repair (install, sign
// in, find the program) only when something is wrong. A billing warning
// (an API key in the environment) always stays on top; the setup card says
// it itself when something is wrong.
import { untrack } from "svelte";
import { agentPrefs } from "../agents/prefs.svelte";
import { providers } from "../agents/providers.svelte";
import Accounts from "../agents/setup/Accounts.svelte";
import SetupCard from "../agents/setup/AgentSetup.svelte";
import { claudeAccounts } from "../agents/setup/claude-accounts.svelte";
import { advice, billingText } from "../agents/setup/claude-texts";
import PlanUsage from "../levels/PlanUsage.svelte";
import type { AgentSetup } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { useOvra } from "../shell/context";

const { transport } = useOvra();
const names = providers(transport);
const accounts = claudeAccounts(transport);

let setup = $state<AgentSetup | null>(null);
let error = $state<string | null>(null);
let busy = $state(false);
let editing = $state(false);
let path = $state("");
let pathError = $state<string | null>(null);

/** With several accounts, ready when the account new tasks start with is signed in. */
const chosen = $derived(accounts.list.length > 1 ? accounts.state(accounts.projectAccount) : undefined);
const ready = $derived(
  chosen ? chosen.setup.state.state === "ready" && setup !== null : setup?.state.state === "ready",
);
const billing = $derived(setup ? billingText(chosen?.setup ?? setup) : null);

$effect(() => untrack(() => void check()));

function text(err: unknown): string {
  if (err instanceof CoreError) return err.error.message;
  return err instanceof Error ? err.message : String(err);
}

async function check(): Promise<void> {
  if (busy) return;
  busy = true;
  try {
    const [reply] = await Promise.all([
      transport.call({ method: "agents.setup", params: { agent: "claude" } }),
      accounts.list.length > 0 ? accounts.load().catch(() => undefined) : undefined,
    ]);
    setup = reply.data;
    path = setup.path ?? "";
    error = null;
  } catch (err) {
    error = text(err);
  } finally {
    busy = false;
  }
}

async function savePath(value: string | null): Promise<void> {
  if (busy) return;
  busy = true;
  pathError = null;
  try {
    setup = (await transport.call({ method: "agents.set_path", params: { agent: "claude", path: value } })).data;
    path = setup.path ?? "";
    editing = false;
  } catch (err) {
    pathError = text(err);
  } finally {
    busy = false;
  }
}
</script>

<div class="claude" data-testid="claude-status" aria-busy={setup === null && !error}>
  {#if ready && billing?.warning}
    <p class="warn" role="note" data-testid="claude-api-key">{billing.warning}</p>
  {/if}
  {#if setup === null && !error}
    <p class="muted">Checking {names.name()}…</p>
  {:else if setup && ready}
    <!-- Rows of the Agents island (Settings B): who is ready and who pays, then the program. -->
    <div class="xrow">
      <span class="text"
        ><strong
          >{chosen
            ? `${names.name()} is ready with the ${chosen.account.name} account`
            : advice(setup, names.name()).title}</strong
        >{#if billing?.paid}<span class="hint" data-testid="claude-billing">{billing.paid}</span>{/if}</span
      >
      <button type="button" class="btn sm" disabled={busy} onclick={() => void check()}>Check again</button>
    </div>
    {#if editing}
      <form
        onsubmit={(event) => {
          event.preventDefault();
          void savePath(path.trim() || null);
        }}
      >
        <label for="claude-pane-path">Path to claude</label>
        <input
          id="claude-pane-path"
          bind:value={path}
          spellcheck="false" autocorrect="off"
          autocomplete="off"
          placeholder="Empty: find it automatically"
          aria-invalid={pathError !== null}
          aria-describedby={pathError ? "claude-pane-path-error" : undefined}
        />
        {#if pathError}<p class="error" id="claude-pane-path-error" role="alert">{pathError}</p>{/if}
        <div class="row">
          <button type="submit" class="btn primary" disabled={busy}>Save path</button>
          <button type="button" class="btn quiet" onclick={() => ((editing = false), (pathError = null))}>Cancel</button>
        </div>
      </form>
    {:else}
      <div class="xrow">
        <!-- The path says itself only when the person set it: a found claude is the default. -->
        <span class="text"
          ><span>Program</span>{#if setup.path}<span class="hint"
              ><code data-testid="claude-executable">{setup.executable ?? setup.path}</code></span
            >{/if}</span
        >
        <button type="button" class="btn sm" onclick={() => (editing = true)}>Set path…</button>
      </div>
    {/if}
    {#if agentPrefs.planLimits}<PlanUsage account={accounts.projectAccount} />{/if}
    <Accounts quiet plain />
  {:else}
    <!-- Something is wrong: the setup card says what, and how to fix it. -->
    {#if error}<p class="error" role="alert">Could not check {names.name()}: {error}</p>{/if}
    <SetupCard open plain />
  {/if}
</div>

<style>
  .claude {
    display: flex;
    flex-direction: column;
    font: var(--t-small);
  }
  /* Its rows share the island's hairline. */
  .claude > :global(* + *) {
    margin-top: var(--sp-2);
    padding-top: var(--sp-2);
    border-top: 1px solid var(--separator);
  }
  p {
    margin: 0;
  }
  strong {
    font: var(--t-headline);
  }
  .muted,
  label {
    font: var(--t-small);
    color: var(--text-2);
  }
  .warn {
    color: var(--warn);
  }
  .error {
    color: var(--danger);
  }
  code {
    font: 13px / 20px var(--mono);
    overflow-wrap: anywhere;
  }
  form {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
  }
  .row {
    display: flex;
    gap: var(--sp-2);
    margin-top: var(--sp-1);
  }
  input {
    height: var(--ctl);
    padding: 0 var(--sp-3);
    font: inherit;
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--r-control);
  }
  @media (forced-colors: active) {
    input {
      border: 1px solid ButtonText;
    }
  }
</style>
