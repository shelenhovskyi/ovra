<script lang="ts">
// Test-only host: the notifications with the shell's context.
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import Notifications from "./Notifications.svelte";

let { transport, workspace, board = false }: { transport: Transport; workspace: Workspace; board?: boolean } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

<Notifications {board} />
