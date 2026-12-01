<script lang="ts">
// Test-only host: a task's Code tab with the context the shell provides.
import type { SessionId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import TaskCode from "./TaskCode.svelte";

let { transport, workspace, session }: { transport: Transport; workspace: Workspace; session: SessionId } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

<TaskCode {session} />
