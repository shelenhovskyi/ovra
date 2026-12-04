<script lang="ts">
// Test-only host: the notifications with the shell's context.
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import Notifications from "./Notifications.svelte";
import type { SystemNotifications } from "./system.svelte";

let { transport, workspace, system }: { transport: Transport; workspace: Workspace; system?: SystemNotifications } =
  $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

<Notifications {system} />
