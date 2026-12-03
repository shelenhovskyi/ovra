<script lang="ts">
// Test-only host: the "N running" button with the shell's context and the live region.
import Announcer from "../kit/Announcer.svelte";
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import RunningButton from "./RunningButton.svelte";

let { transport, workspace }: { transport: Transport; workspace: Workspace } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

<Announcer />
<RunningButton />
