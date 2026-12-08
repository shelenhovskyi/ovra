<script lang="ts">
// Browse plugins (docs/specs/plugins.md): the official Claude marketplaces
// and the ones this project names once it is trusted. Install runs the
// person's own `claude plugin install`, on for agents in this project
// only; a marketplace the project names is added by its own press.
import { untrack } from "svelte";
import type { Market, MarketPlugin, ProjectId } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";

let {
  transport,
  project,
  installed,
  close,
}: {
  transport: Transport;
  project: ProjectId;
  /** A plugin was installed: the catalog shows it. */
  installed: (id: string) => void;
  close: () => void;
} = $props();

let query = $state("");
let market = $state<Market | null>(null);
let error = $state("");
let asking = $state<string | null>(null);
let busy = $state<string | null>(null);
let latest = 0;
let timer: ReturnType<typeof setTimeout> | undefined;

$effect(() => {
  const q = query;
  untrack(() => {
    clearTimeout(timer);
    // The first read at once; a search when typing stops.
    if (market) timer = setTimeout(() => void load(q), 250);
    else void load(q);
  });
  return () => clearTimeout(timer);
});

async function load(q: string): Promise<void> {
  const request = ++latest;
  try {
    const reply = await transport.call({ method: "catalog.market", params: { project, query: q } });
    if (request !== latest) return;
    market = reply.data;
    error = "";
  } catch (err) {
    if (request === latest) error = message(err);
  }
}

function message(err: unknown): string {
  return err instanceof CoreError ? err.error.message : String(err);
}

async function install(plugin: MarketPlugin): Promise<void> {
  busy = plugin.id;
  error = "";
  try {
    const seen = plugin.command === undefined ? {} : { command: plugin.command };
    await transport.call({ method: "catalog.install", params: { project, id: plugin.id, ...seen } });
    asking = null;
    installed(plugin.id);
  } catch (err) {
    error = message(err);
  } finally {
    busy = null;
  }
}

async function add(name: string, source: string): Promise<void> {
  busy = name;
  error = "";
  try {
    await transport.call({ method: "catalog.add_marketplace", params: { project, name, source } });
    await load(query);
  } catch (err) {
    error = message(err);
  } finally {
    busy = null;
  }
}
</script>

<section class="market" aria-labelledby="market-title" data-testid="plugin-market">
  <div class="head">
    <h3 id="market-title" class="title">Plugins</h3>
    <button type="button" class="btn quiet sm" onclick={close}>Done</button>
  </div>
  <input
    type="search"
    placeholder="Search plugins"
    aria-label="Search plugins"
    bind:value={query}
    data-testid="market-search"
  />
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if market}
    {#each market.named as named (named.name)}
      <p class="named" data-testid="market-named">
        <span>This project uses the <strong>{named.name}</strong> marketplace{#if named.source}
            (<code>{named.source}</code>){/if}.</span
        >
        {#if named.blocked}
          <span class="muted">{named.blocked}</span>
        {:else}
          <button type="button" class="btn sm" disabled={busy !== null} onclick={() => void add(named.name, named.source)}>Add</button>
        {/if}
      </p>
    {/each}
    {#if market.plugins.length === 0}
      <p class="muted">{query ? `No plugin matches “${query}”.` : "No plugins to show."}</p>
    {/if}
    <ul aria-label="Plugins">
      {#each market.plugins as plugin (plugin.id)}
        <li data-testid="market-plugin">
          <div class="row">
            <span class="name">{plugin.name}</span>
            <span class="muted from">{plugin.marketplace}</span>
            {#if plugin.blocked}
              <span class="muted" title={plugin.blocked}>Terminal only</span>
            {:else if plugin.installed}
              <span class="muted">Installed</span>
            {:else}
              <button type="button" class="btn sm" disabled={busy !== null} onclick={() => (asking = plugin.id)}
                >Install</button
              >
            {/if}
          </div>
          {#if plugin.description}<p class="description">{plugin.description}</p>{/if}
          {#if asking === plugin.id}
            <div class="confirm" role="group" aria-label={`Install ${plugin.name}`} data-testid="market-confirm">
              <p>
                Ovra runs your <code>claude plugin install {plugin.id}</code>{#if plugin.source}, from
                  <code>{plugin.source}</code>{/if}. Agents in this project get it; your own claude in a terminal
                does not. Its tool servers stay off.
              </p>
              {#if plugin.command !== undefined}
                <p data-testid="market-command">
                  To install, it runs this on your computer, with your rights:
                  <code class="command">{plugin.command}</code>
                </p>
              {/if}
              <div class="buttons">
                <button class="btn quiet" type="button" onclick={() => (asking = null)}>Cancel</button>
                <button type="button" class="btn primary" disabled={busy !== null} onclick={() => void install(plugin)}
                  data-testid="market-install">{busy === plugin.id ? "Installing…" : "Install"}</button
                >
              </div>
            </div>
          {/if}
        </li>
      {/each}
    </ul>
    {#if market.total > market.plugins.length}
      <p class="muted">{market.plugins.length} of {market.total}. Search to find others.</p>
    {/if}
  {:else if !error}
    <p class="muted">Reading the marketplaces…</p>
  {/if}
</section>

<style>
  .market {
    max-width: 720px;
    padding: var(--sp-3) var(--sp-5) var(--scroll-end);
    overflow-y: auto;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-2);
  }
  .title {
    margin: 0 0 var(--sp-2);
    font: var(--t-title2);
    letter-spacing: -0.02em;
  }
  input[type="search"] {
    width: 100%;
    height: var(--ctl);
    margin: 0 0 var(--sp-3);
    padding: 0 var(--sp-2);
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--r-control);
  }
  p {
    margin: 0 0 var(--sp-2);
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    padding: var(--sp-2) 0;
    border-bottom: 1px solid var(--separator);
  }
  .row {
    display: flex;
    gap: var(--sp-2);
    align-items: center;
  }
  .name {
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .from {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    font: var(--t-small);
  }
  .description {
    margin: var(--sp-1) 0 0;
    color: var(--text-2);
  }
  .command {
    display: block;
    margin-top: var(--sp-1);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .named {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-2);
    align-items: center;
  }
  .muted {
    color: var(--text-2);
  }
  .error {
    color: var(--danger);
  }
  .confirm {
    margin: var(--sp-2) 0 0;
    padding: var(--sp-2) var(--sp-3);
    background: var(--s2);
    border-radius: var(--r-md);
  }
  .buttons {
    display: flex;
    gap: var(--btn-gap);
    justify-content: flex-end;
  }
  @media (forced-colors: active) {
    input[type="search"] {
      border: 1px solid ButtonText;
    }
  }
</style>
