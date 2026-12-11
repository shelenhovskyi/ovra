<script lang="ts">
// A preparing worker's setup under its row (docs/specs/worktree-setup.md):
// the end of the current step's output on request, after a failed step
// the reason with Retry and Start anyway, steps new to the project (or
// changed since the person allowed them) with Allow and run, and a note on
// copied files that look like secrets, which its agent can read.

import type { SessionId, SetupProgress } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { openSettings } from "../settings/commands";
import { useOvra } from "../shell/context";
import { agentSessions } from "./sessions.svelte";
import { stepLine } from "./worktrees";

const {
  session,
  setup,
  secrets = [],
}: { session: SessionId; setup: SetupProgress | null; secrets?: string[] } = $props();

const sessions = agentSessions(useOvra().transport);
let open = $state(false);
let busy = $state(false);
let error = $state<string | null>(null);
const failed = $derived(setup !== null && setup.failed !== null);
const logId = $derived(`setup-log-${session}`);

const allow = $derived(setup?.allow ?? null);

async function retry(skip: boolean, allowed?: string): Promise<void> {
  busy = true;
  error = null;
  try {
    await sessions.retrySetup(session, skip, allowed);
  } catch (e) {
    error = e instanceof CoreError ? e.message : String(e);
  } finally {
    busy = false;
  }
}
</script>

<div class="setup" data-testid="worker-setup" data-session={session} role="group" aria-label="Worktree setup">
  {#if secrets.length > 0}
    <p class="note" data-testid="worker-setup-secrets">
      Copied into this worker's folder, where its agent can read them: {secrets.join(", ")}. For tokens, use
      <button type="button" class="link" onclick={() => openSettings("network")}>project secrets</button> instead.
    </p>
  {/if}
  {#if allow}
    <p class="note" data-testid="worker-setup-allow">New setup steps for this project, to run in each task's copy:</p>
    <pre class="log" data-testid="worker-setup-steps">{allow.commands.join("\n")}</pre>
  {:else if setup?.failed}
    <p class="why" data-testid="worker-setup-failed">Step {stepLine(setup)} {setup.failed}</p>
  {/if}
  <div class="actions">
    {#if setup && setup.log.length > 0}
      <button type="button" class="btn sm" aria-expanded={open} aria-controls={logId} onclick={() => (open = !open)}
        >{open ? "Hide output" : "Show output"}</button
      >
    {/if}
    {#if failed}
      <span class="end">
        <button
          type="button"
          class="btn sm"
          disabled={busy}
          title="Start without a ready copy"
          onclick={() => void retry(true)}>Start anyway</button
        >
        {#if allow}
          <button
            type="button"
            class="btn primary sm"
            disabled={busy}
            title="Run these steps now and in this project's next copies"
            onclick={() => void retry(false, allow.fingerprint)}>Allow and run</button
          >
        {:else}
          <button type="button" class="btn primary sm" disabled={busy} onclick={() => void retry(false)}>Retry</button>
        {/if}
      </span>
    {/if}
  </div>
  {#if open && setup}
    <pre id={logId} class="log" data-testid="worker-setup-log">{setup.log.join("\n")}</pre>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</div>

<style>
  .setup {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    padding: 0 var(--sp-2) var(--sp-2) calc(var(--sp-6) + var(--sp-1));
  }
  .why {
    margin: 0;
    font-size: var(--fs-ui);
    color: var(--danger);
    overflow-wrap: anywhere;
  }
  .note {
    margin: 0;
    font-size: var(--fs-ui);
    color: var(--text-2);
    overflow-wrap: anywhere;
  }
  .link {
    min-height: 0;
    padding: 0;
    font: inherit;
    background: none;
    border: 0;
    color: var(--accent);
    text-decoration: underline;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
  }
  .end {
    display: flex;
    gap: var(--btn-gap);
    margin-left: auto;
  }
  .log {
    margin: 0;
    max-height: 160px;
    overflow: auto;
    padding: var(--sp-2) var(--sp-2);
    border-radius: var(--radius-sm);
    background: var(--s3);
    font-family: var(--mono);
    font-size: var(--fs-ui-sm);
    color: var(--text-2);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .error {
    margin: 0;
    font-size: var(--fs-ui);
    color: var(--danger);
  }
</style>
