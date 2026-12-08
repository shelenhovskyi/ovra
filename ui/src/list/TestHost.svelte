<script lang="ts">
// Test-only host: the list with the shell's context.
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import List from "./List.svelte";

let { transport, workspace, rail = false }: { transport: Transport; workspace: Workspace; rail?: boolean } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

<List coordinator={{ text: "", fresh: false, replies: 2 }} {rail} />
