<script lang="ts">
// One press for every tool server of a trusted project's .mcp.json that
// is off (docs/specs/project-mcp.md, "Turn on all"), as
// Claude Code asks once. It lists what each server runs or reaches before
// the press. A server that changed since it was turned on stays off here:
// it is turned on again in Skills and instructions, one by one, after a
// look at what changed. "Not now" hides the line for these servers in this
// browser; a new server brings it back.
import type { CatalogItem, Project } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";

let { transport, project }: { transport: Transport; project: Project | null } = $props();

const KEY = "ovra.servers-not-now";

function readSkipped(): Record<string, string> {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    return typeof value === "object" && value !== null ? (value as Record<string, string>) : {};
  } catch {
    return {};
  }
}

let skipped = $state(readSkipped());
let servers = $state<CatalogItem[]>([]);
let busy = $state(false);
let error = $state("");
let latest = 0;

/** Off: not changed since a press (those are looked at one by one), not blocked. */
const fresh = $derived(servers.filter((s) => s.server && !s.server.on && !s.server.changed && !s.server.blocked));
const names = $derived(fresh.map((s) => s.name).join("\n"));
const shown = $derived(!!project?.trusted && fresh.length > 0 && skipped[project.id] !== names);

async function load(id: string): Promise<void> {
  const request = ++latest;
  try {
    const reply = await transport.call({ method: "catalog.list", params: { project: id, personal: false } });
    if (request !== latest) return;
    servers = reply.data.items.filter((item) => item.kind === "mcp_server" && item.path === ".mcp.json");
  } catch {
    // Skills and instructions shows why the list could not be read.
    if (request === latest) servers = [];
  }
}

$effect(() => {
  const id = project?.id;
  const trusted = project?.trusted;
  servers = [];
  error = "";
  if (id && trusted) void load(id);
});

// .mcp.json changed, or a switch in Skills and instructions moved.
$effect(() =>
  transport.onEvent((event) => {
    const id = project?.id;
    if (!id || !project?.trusted || event.type !== "fs.changed" || event.data.project !== id) return;
    if (event.data.paths.some((p) => p === ".mcp.json")) void load(id);
  }),
);

async function turnOnAll(): Promise<void> {
  const id = project?.id;
  if (!id || busy) return;
  busy = true;
  error = "";
  try {
    for (const server of fresh) {
      await transport.call({ method: "catalog.set_server", params: { project: id, name: server.name, on: true } });
    }
  } catch (err) {
    error = err instanceof CoreError ? err.error.message : String(err);
  } finally {
    await load(id);
    busy = false;
  }
}

function notNow(): void {
  if (!project) return;
  skipped[project.id] = names;
  try {
    localStorage.setItem(KEY, JSON.stringify(skipped));
  } catch {
    // Storage may be full or blocked: hidden for this window only.
  }
}

/** What turning it on lets agents use: the host it reaches or the command it runs. */
function what(item: CatalogItem): string {
  return item.server?.host ? `reaches ${item.server.host}` : `runs ${item.description ?? "a command"}`;
}
</script>

{#if shown}
  <section class="servers" aria-labelledby="servers-all-title" data-testid="servers-all">
    <h3 id="servers-all-title">Tool servers in .mcp.json</h3>
    <ul>
      {#each fresh as server (server.name)}
        <li><code>{server.name}</code> <span class="what">{what(server)}</span></li>
      {/each}
    </ul>
    <div class="row">
      <button
        type="button"
        class="btn sm primary"
        disabled={busy}
        title="Agents in this project get their tools, inside the agent's sandbox where one runs. Their tool calls ask as the task's access level says. A host a server reaches goes on the project's network list. A server that changes in .mcp.json turns off again."
        data-testid="servers-all-on"
        onclick={turnOnAll}>Turn on all</button
      >
      <button type="button" class="btn sm quiet" onclick={notNow}>Not now</button>
    </div>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
  </section>
{/if}

<style>
  .servers {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding: var(--sp-3);
    font-size: 13px;
    background: var(--s2);
    border-radius: var(--radius);
  }
  h3 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    line-height: 24px;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    overflow-wrap: anywhere;
  }
  code {
    font-size: 12px;
  }
  .what {
    color: var(--text-2);
  }
  .row {
    display: flex;
    gap: var(--btn-gap);
  }
  .error {
    margin: 0;
    color: var(--danger);
  }
</style>
