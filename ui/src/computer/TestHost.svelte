<script lang="ts">
// Test-only host: the top bar's computer word with the shell's context.
import Announcer from "../kit/Announcer.svelte";
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import ComputerWord from "./ComputerWord.svelte";

let { transport, workspace }: { transport: Transport; workspace: Workspace } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

<Announcer />
<ComputerWord />
