<script lang="ts">
// Test-only host: the panel with the context the shell provides.
import type { SimulatorStatus } from "../lib/protocol/simulator";
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import SimulatorPanel from "./SimulatorPanel.svelte";

let { transport, workspace, status }: { transport: Transport; workspace: Workspace; status: SimulatorStatus } =
  $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

<SimulatorPanel {status} project="p1" onchanged={() => {}} />
