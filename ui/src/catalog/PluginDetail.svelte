<script lang="ts">
// One installed plugin in Skills and instructions (docs/specs/plugins.md):
// what it brings into the project, and for Claude whether Ovra's agents get
// it here. Turning off one the person uses everywhere only narrows, so it
// happens at once; turning on one they keep off says first what runs.
import type { Plugin, ProjectId } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import { AGENT_NAMES, eventName } from "./texts";

let {
  transport,
  project,
  plugin,
  changed,
}: {
  transport: Transport;
  project: ProjectId;
  plugin: Plugin;
  /** It was turned on or off: the list is read again. */
  changed: () => void;
} = $props();

let asking = $state(false);
let busy = $state(false);
let error = $state("");

const brings = $derived(plugin.brings);
const kind = $derived(
  ["Plugin", AGENT_NAMES[plugin.agent], plugin.marketplace, plugin.version].filter(Boolean).join(" · "),
);
const lists = $derived(
  [
    { title: "Skills", names: brings.skills },
    { title: "Commands", names: brings.commands },
    { title: "Subagents", names: brings.subagents },
  ].filter((list) => list.names.length > 0),
);

async function set(on: boolean): Promise<void> {
  if (busy) return;
  busy = true;
  error = "";
  try {
    await transport.call({ method: "catalog.set_plugin", params: { project, id: plugin.id, on } });
    asking = false;
    changed();
  } catch (err) {
    error = err instanceof CoreError ? err.error.message : String(err);
  } finally {
    busy = false;
  }
}
</script>

<article class="detail" aria-labelledby="plugin-title" data-testid="plugin-detail">
  <p class="kind">{kind}</p>
  <h3 id="plugin-title" class="title">{plugin.name}</h3>
  {#if plugin.description}<p class="description">{plugin.description}</p>{/if}
  {#if plugin.problem}<p class="warn">{plugin.problem}</p>{/if}

  {#if plugin.here}
    <section aria-labelledby="plugin-here-title">
      <h4 id="plugin-here-title">In Ovra</h4>
      <label class="switch">
        <input
          type="checkbox"
          role="switch"
          checked={plugin.here.on}
          disabled={busy}
          data-testid="plugin-switch"
          onclick={(e) => {
            e.preventDefault();
            if (plugin.here?.on) void set(false);
            else if (plugin.yours) void set(true);
            else asking = true;
          }}
        />
        Give agents in this project this plugin
      </label>
      {#if asking}
        <div class="confirm" role="group" aria-label="Turn the plugin on" data-testid="plugin-confirm">
          <p>
            Agents in this project get what it brings, listed below.
            {#if plugin.runs_code}
              What it runs by itself stays inside the agent's sandbox; a session without one leaves the plugin off.
            {/if}
            Your own claude in a terminal does not get it.
          </p>
          <div class="buttons">
            <button class="btn quiet" type="button" onclick={() => (asking = false)}>Cancel</button>
            <button type="button" class="btn primary" disabled={busy} onclick={() => void set(true)}
              data-testid="plugin-turn-on">Turn on</button
            >
          </div>
        </div>
      {:else if plugin.here.sandbox_only}
        <p class="muted" data-testid="plugin-sandbox-only">
          Off in sessions without a sandbox, such as Full access: what it runs by itself runs only inside one.
        </p>
      {/if}
      {#if error}<p class="error" role="alert">{error}</p>{/if}
    </section>
  {/if}

  {#each lists as list (list.title)}
    <h4>{list.title}</h4>
    <p class="names">{list.names.join(", ")}</p>
  {/each}
  {#if brings.hooks.length > 0}
    <h4>Hooks</h4>
    <ul data-testid="plugin-hooks">
      {#each brings.hooks as hook, i (i)}
        <li>
          {eventName(hook.event)}{#if hook.matcher}<span class="muted"> · {hook.matcher}</span>{/if}
          <code>{hook.command}</code>
        </li>
      {/each}
    </ul>
  {/if}
  {#if brings.servers.length > 0}
    <h4>Tool servers</h4>
    <ul>
      {#each brings.servers as server (server.name)}
        <li><span class="name">{server.name}</span> <code>{server.description}</code></li>
      {/each}
    </ul>
    <p class="muted">Agents in Ovra do not get a plugin's tool servers yet.</p>
  {/if}
  {#if brings.other.length > 0}
    <h4>Also</h4>
    <p class="names">{brings.other.join(", ")}</p>
  {/if}
</article>

<style>
  .detail {
    max-width: 720px;
    padding: var(--sp-3) var(--sp-5) var(--sp-6);
    overflow-y: auto;
  }
  p {
    margin: 0 0 var(--sp-2);
  }
  .kind {
    font: var(--t-caption);
    color: var(--text-2);
  }
  .title {
    margin: 0 0 var(--sp-2);
    font: var(--t-title2);
    letter-spacing: -0.02em;
    overflow-wrap: anywhere;
  }
  h4 {
    margin: var(--sp-3) 0 var(--sp-1);
    font: var(--t-caption);
    font-weight: 600;
    color: var(--text-2);
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    margin: 0 0 var(--sp-1);
    overflow-wrap: anywhere;
  }
  code {
    margin-left: var(--sp-1);
  }
  .names {
    overflow-wrap: anywhere;
  }
  .name {
    font-weight: 500;
  }
  .muted {
    color: var(--text-2);
  }
  .warn {
    color: var(--warn);
  }
  .error {
    color: var(--danger);
  }
  label {
    display: flex;
    gap: var(--sp-2);
    align-items: center;
  }
  input[type="checkbox"] {
    accent-color: var(--accent);
  }
  .confirm {
    margin: var(--sp-2) 0;
    padding: var(--sp-2) var(--sp-3);
    background: var(--s2);
    border-radius: var(--r-md);
  }
  .buttons {
    display: flex;
    gap: var(--btn-gap);
    justify-content: flex-end;
  }
</style>
