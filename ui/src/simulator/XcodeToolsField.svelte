<script lang="ts">
// Settings > Agents, in an iOS project on a Mac whose Xcode has tools for
// agents (docs/specs/simulator.md): one switch gives the project's agents
// Xcode's own MCP server. Nothing shows anywhere else.
import { untrack } from "svelte";
import type { SimulatorStatus } from "../lib/protocol/simulator";
import { CoreError } from "../lib/transport";
import { useOvra } from "../shell/context";

const { transport, workspace } = useOvra();
const project = $derived(workspace.project?.id ?? null);
let status = $state<SimulatorStatus | null>(null);
let error = $state<string | null>(null);
let busy = $state(false);
let box = $state<HTMLInputElement>();

$effect(() => {
  const id = project;
  status = null;
  if (!id) return;
  untrack(() => {
    void transport.call({ method: "simulator.status", params: { project: id } }).then(
      ({ data }) => {
        if (project === id) status = data;
      },
      () => undefined,
    );
  });
});

const shows = $derived(!!status?.available && status.mobile && status.xcode_tools);

async function set(on: boolean): Promise<void> {
  const id = project;
  if (!id || busy) return;
  busy = true;
  error = null;
  try {
    await transport.call({ method: "simulator.use_xcode_tools", params: { project: id, on } });
    if (status && project === id) status = { ...status, xcode_tools_on: on };
  } catch (err) {
    if (project !== id) return;
    error = err instanceof CoreError ? err.error.message : String(err);
    // The box shows what is, not what was pressed.
    if (box) box.checked = !!status?.xcode_tools_on;
  } finally {
    busy = false;
  }
}
</script>

{#if shows && status}
  <div class="xrow">
    <span class="text"><label for="xcode-tools">Xcode tools</label></span>
    <input
      id="xcode-tools"
      type="checkbox"
      role="switch"
      bind:this={box}
      checked={status.xcode_tools_on}
      disabled={busy}
      title="Agents in this project use Xcode's own tools: builds, previews, its console. Xcode asks you once to allow it."
      onchange={(e) => void set(e.currentTarget.checked)}
      data-testid="xcode-tools"
    />
  </div>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
{/if}

<style>
  .xrow {
    min-height: calc(44px - 2 * var(--sp-2));
  }
  .error {
    margin: 0;
    color: var(--danger);
    font: var(--t-small);
  }
</style>
