<script lang="ts">
// Keys, a pane of Settings (docs/specs/secrets-consent.md): tokens agents use
// without seeing them. The netproxy adds one only to requests for its host,
// after the person allowed it for the task, or always by a UseKey rule. A
// key's value is typed here, sent to the core once and never shown again.
// In a mobile app project, a test account's password goes here too: Ovra
// types it into the simulator's password field, never sends it anywhere.
import { tick, untrack } from "svelte";
import { agentSessions } from "../agents/sessions.svelte";
import type { PolicyRule, SecretInfo } from "../lib/protocol";
import { ProjectPolicy, reason } from "../policy/policy.svelte";
import { projectSandbox } from "../settings/sandbox";
import { useOvra } from "../shell/context";
import { message, ProjectAccess } from "./access.svelte";
import { parseHost, reaches } from "./hosts";
import { type KeyPreset, OTHER, PRESETS } from "./presets";

type Consent = "ask" | "always" | "off";

const { transport, workspace } = useOvra();
const access = new ProjectAccess(transport);
const policy = new ProjectPolicy(transport);
const sessions = agentSessions(transport);

/** The key being added: from a preset or "Other API", until it is saved or cancelled. */
let adding = $state<{ preset: KeyPreset | null; secret: SecretInfo } | null>(null);
let value = $state("");
let error = $state<string | null>(null);
let busy = $state(false);
let root = $state<HTMLElement>();
/** The project is a mobile app on a computer with the simulator. */
let mobile = $state(false);

const own = $derived(access.allowlist?.project.hosts ?? []);
const base = $derived(access.allowlist?.base.hosts ?? []);
const storeReady = $derived(access.store?.state === "available");
const sandbox = $derived(workspace.project ? projectSandbox(sessions.inProject(workspace.project.id)) : null);

$effect(() => () => access.dispose());

// Read the keys, and again for another project. Whatever was typed for one
// project is never sent for another.
$effect(() => {
  const project = workspace.project?.id ?? null;
  untrack(() => {
    cancel();
    void access.show(project);
    void policy.show(project);
    mobile = false;
    if (project) void simulatorHere(project);
    if (project) sessions.show(project).catch(() => {});
  });
});

async function simulatorHere(project: string): Promise<void> {
  try {
    const status = await transport.call({ method: "simulator.status", params: { project } });
    if (workspace.project?.id === project) mobile = status.data.available && status.data.mobile;
  } catch {
    // No simulator here: nothing to offer.
  }
}

function isKeyRule(rule: PolicyRule, name: string): boolean {
  return rule.tool === "UseKey" && rule.match === name;
}

/** What the project's UseKey rules say about `name`: deny wins, then ask, as in the core; a rule without a match is every key's. */
function consentOf(name: string): Consent {
  const rules = (policy.rules ?? []).filter((r) => r.tool === "UseKey" && (r.match === undefined || r.match === name));
  if (rules.some((r) => r.action === "deny")) return "off";
  if (rules.some((r) => r.action === "ask")) return "ask";
  return rules.some((r) => r.action === "auto" && r.match === name) ? "always" : "ask";
}

/** Replaces `name`'s UseKey rules: none asks, `auto` always allows, `deny` is off. */
async function setConsent(name: string, consent: Consent): Promise<void> {
  const current = policy.rules;
  if (!current) return;
  const kept = current.filter((r) => !isKeyRule(r, name));
  const rule = (action: "auto" | "deny"): PolicyRule => ({ tool: "UseKey", match: name, action });
  const next = consent === "ask" ? kept : [...kept, rule(consent === "always" ? "auto" : "deny")];
  try {
    await policy.save(next, current);
    error = null;
  } catch (err) {
    error = reason(err);
  }
}

async function start(preset: KeyPreset | null, simulator = false): Promise<void> {
  const secret = simulator
    ? { name: "tester", host: "", header: "", prefix: "", simulator }
    : (preset?.secret ?? OTHER);
  adding = { preset, secret: { ...secret } };
  value = "";
  error = null;
  await tick();
  focusForm();
}

/** The field, or the form's heading while the keychain is still checked: focus never falls to the page. */
function focusForm(): void {
  const field = root?.querySelector<HTMLInputElement>("[data-testid=key-value]:enabled, [data-testid=store-retry]");
  (field ?? root?.querySelector<HTMLElement>("[data-testid=add-title]"))?.focus();
}

// The keychain answered while the form's heading held focus, which the answer
// may have replaced: hand focus to the field or to Check again.
$effect(() => {
  if (access.store?.state && adding)
    untrack(() =>
      tick().then(() => {
        const at = document.activeElement;
        if (at === document.body || at === root?.querySelector("[data-testid=add-title]")) focusForm();
      }),
    );
});

function cancel(): void {
  adding = null;
  value = "";
  error = null;
}

async function save(event: SubmitEvent): Promise<void> {
  event.preventDefault();
  if (!adding || busy) return;
  if (!value) {
    error = adding.secret.simulator ? "Type the password." : "Paste the key.";
    return;
  }
  const typed = adding.secret;
  const variable = typed.variable?.trim();
  const secret: SecretInfo = typed.simulator
    ? { name: typed.name.trim(), host: "", header: "", prefix: "", simulator: true }
    : {
        name: typed.name.trim(),
        host: typed.host.trim().toLowerCase(),
        header: typed.header.trim(),
        prefix: typed.prefix,
        ...(variable ? { variable } : {}),
      };
  busy = true;
  try {
    await access.setSecret(secret, value);
    // The key goes nowhere its host is not allowed: allow it in the same step.
    const parsed = parseHost(secret.host);
    if (!secret.simulator && !("error" in parsed) && access.allowlist && !reaches([...base, ...own], secret.host)) {
      await access.setHosts([...own, parsed]);
    }
    cancel();
  } catch (err) {
    error = message(err);
  } finally {
    busy = false;
  }
}

async function remove(name: string): Promise<void> {
  if (busy) return;
  busy = true;
  try {
    // The core drops the key's UseKey rules with it.
    await access.removeSecret(name);
    error = null;
  } catch (err) {
    error = message(err);
  } finally {
    busy = false;
  }
}
</script>

<div class="keys" data-testid="keys" bind:this={root}>
  {#if workspace.project}
    {#if access.error}
      <p class="error" role="alert">Could not read the project's keys: {access.error}</p>
    {/if}
    {#if sandbox === "none"}
      <p class="warn note" role="note" data-testid="keys-unsandboxed">
        Agents here run without a sandbox: Ovra adds no keys for them, and they could read your keychain like any
        program you run.
      </p>
    {/if}
    {#if access.secrets.length > 0}
      <ul aria-label="Keys">
        {#each access.secrets as secret (secret.name)}
          <li data-testid="key">
            <strong>{secret.name}</strong>
            {#if secret.simulator}
              <span class="muted">password for the simulator</span>
            {:else}
              <span class="muted"
                >for <code>{secret.host}</code>{#if secret.variable}, as <code>${secret.variable}</code>{/if}</span
              >
            {/if}
            {#if !secret.simulator && access.allowlist && !reaches([...base, ...own], secret.host)}
              <span class="warn">Agents cannot reach this host.</span>
            {/if}
            <label class="consent">
              <span class="sr-only">When agents use {secret.name}</span>
              <select
                value={consentOf(secret.name)}
                disabled={!policy.rules}
                data-testid="key-consent"
                onchange={(event) => void setConsent(secret.name, event.currentTarget.value as Consent)}
              >
                <option value="ask">Ask each task</option>
                <option value="always">Always allow</option>
                <option value="off">Off</option>
              </select>
            </label>
            <button class="btn danger sm" type="button" aria-label={`Remove key ${secret.name}`} onclick={() => void remove(secret.name)}
              >Remove</button
            >
          </li>
        {/each}
      </ul>
    {:else if !access.loading && !access.error}
      <p class="muted" data-testid="keys-empty">No keys for this project yet.</p>
    {/if}

    {#if !adding}
      <div class="presets" role="group" aria-label="Add a key">
        {#each PRESETS as preset (preset.id)}
          <button class="btn" type="button" data-preset={preset.id} onclick={() => void start(preset)}>{preset.label}</button>
        {/each}
        <button class="btn" type="button" data-preset="other" onclick={() => void start(null)}>Other API…</button>
        {#if mobile}
          <button class="btn" type="button" data-preset="simulator" onclick={() => void start(null, true)}
            >Simulator password…</button
          >
        {/if}
      </div>
    {:else if access.store?.state === "unavailable"}
      <div class="warn" role="note" data-testid="store-unavailable">
        <p>Keys can't be saved: the system keychain is not reachable. Ovra never keeps keys in a file.</p>
        <button class="btn" type="button" data-testid="store-retry" onclick={() => void access.reload()}>
          {access.loading ? "Checking…" : "Check again"}
        </button>
        <button class="btn quiet" type="button" onclick={cancel}>Cancel</button>
        <details>
          <summary>Details</summary>
          <code data-testid="store-reason">{access.store.reason}</code>
        </details>
      </div>
    {:else}
      <form class="add" onsubmit={save} aria-label="Add a key">
        <h3 tabindex="-1" data-testid="add-title">
          {adding.secret.simulator
            ? "Simulator password"
            : adding.preset
              ? `${adding.preset.label} key`
              : "Key for another API"}
        </h3>
        {#if adding.secret.simulator}
          <p class="warn" data-testid="simulator-risk">
            Use a test account: the app agents build can read what Ovra types into it.
          </p>
        {:else if adding.preset}
          <p class="muted">
            {adding.preset.hint}
            <a
              href={adding.preset.url}
              onclick={(event) => {
                event.preventDefault();
                if (adding?.preset) void transport.call({ method: "open.url", params: { url: adding.preset.url } });
              }}>Make one</a
            >
          </p>
        {/if}
        <fieldset disabled={!storeReady}>
          <!-- Not type=password: browsers would offer to keep the key in their own password store. -->
          <label
            >{adding.secret.simulator ? "Password" : "Key"} <input
              class="token"
              bind:value
              placeholder="Paste it here"
              autocomplete="off"
              autocapitalize="off"
              spellcheck="false" autocorrect="off"
              data-1p-ignore
              data-lpignore="true"
              data-testid="key-value"
            /></label
          >
          {#if adding.secret.simulator}
            <label>Name <input bind:value={adding.secret.name} autocomplete="off" data-testid="key-name" /></label>
          {:else}
          <details open={!adding.preset}>
            <summary>Advanced</summary>
            <div class="fields">
              <label>Name <input bind:value={adding.secret.name} placeholder="deploy" autocomplete="off" data-testid="key-name" /></label>
              <label
                >Host <input bind:value={adding.secret.host} placeholder="api.example.com" autocomplete="off" spellcheck="false" autocorrect="off" data-testid="key-host" /></label
              >
              <label>Header <input bind:value={adding.secret.header} autocomplete="off" spellcheck="false" autocorrect="off" /></label>
              <label>Prefix <input bind:value={adding.secret.prefix} autocomplete="off" spellcheck="false" autocorrect="off" /></label>
              <label
                >Variable <input
                  bind:value={adding.secret.variable}
                  placeholder="DEPLOY_TOKEN"
                  autocomplete="off"
                  spellcheck="false" autocorrect="off"
                  data-testid="key-variable"
                /></label
              >
            </div>
            <p class="muted">
              Agents see the variable with a stand-in, so their tools start; Ovra puts the real key in the header.
            </p>
          </details>
          {/if}
          <div class="buttons">
            <button class="btn quiet" type="button" onclick={cancel}>Cancel</button>
            <button type="submit" class="btn primary">{adding.secret.simulator ? "Save password" : "Save key"}</button>
          </div>
        </fieldset>
        <p class="muted" data-testid={storeReady ? "store-available" : undefined}>
          {storeReady && access.store?.state === "available"
            ? `Kept in ${access.store.name}, never shown again. Ovra asks you before an agent uses it.`
            : "Checking the keychain…"}
        </p>
      </form>
    {/if}
    {#if error}
      <p class="error" role="alert">{error}</p>
    {/if}
  {/if}
</div>

<style>
  .muted,
  label {
    color: var(--text-2);
    font-size: 13px;
  }
  .note {
    margin: 0 0 var(--sp-2);
  }
  input,
  select {
    font: inherit;
    padding: var(--sp-1) var(--sp-3);
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--r-control);
    height: var(--ctl);
  }
  input:disabled,
  select:disabled {
    cursor: not-allowed;
    opacity: 0.55;
  }
  @media (forced-colors: active) {
    input,
    select {
      border: 1px solid ButtonText;
    }
  }
  .error {
    color: var(--danger);
    margin: var(--sp-2) 0;
  }
  .warn {
    color: var(--warn);
    font-size: 13px;
  }
  p.warn,
  div.warn {
    padding: var(--sp-2) var(--sp-3);
    border-radius: var(--r-md);
    background: var(--warn-soft);
  }
  div.warn p {
    margin: 0 0 var(--sp-2);
  }
  div.warn code {
    display: block;
    margin-top: var(--sp-1);
    color: var(--text-2);
    overflow-wrap: anywhere;
  }
  ul {
    list-style: none;
    display: grid;
    gap: var(--sp-1);
    margin: var(--sp-2) 0;
    padding: 0;
  }
  li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-2);
    padding: var(--sp-2) var(--sp-3);
    border-radius: var(--r-md);
    background: var(--s1);
  }
  .consent {
    margin-left: auto;
  }
  .presets,
  .buttons {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--btn-gap);
    margin: var(--sp-2) 0;
  }
  .add {
    margin: var(--sp-2) 0;
    padding: var(--sp-3);
    border-radius: var(--r-md);
    background: var(--s1);
  }
  h3 {
    margin: 0 0 var(--sp-1);
    font-size: 13px;
    font-weight: 600;
  }
  fieldset {
    margin: 0;
    padding: 0;
    border: 0;
    display: grid;
    gap: var(--sp-2);
  }
  label {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
  }
  .fields {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-2);
    margin-top: var(--sp-2);
  }
  .token {
    -webkit-text-security: disc;
  }
  summary {
    cursor: pointer;
    font-size: 13px;
    color: var(--text-2);
  }
  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
