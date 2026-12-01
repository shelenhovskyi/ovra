<script lang="ts">
// Test-only host: the centre showing the task `session`, with the shell's context.
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import TaskCentre from "./TaskCentre.svelte";

let { transport, workspace, session }: { transport: Transport; workspace: Workspace; session: string } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

<TaskCentre {session} />
