<script lang="ts">
// Test-only host: Claude's setup card, the accounts and the project's trust card, with the shell's context.
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import Accounts from "./setup/Accounts.svelte";
import AgentSetup from "./setup/AgentSetup.svelte";
import ProjectTrust from "./setup/ProjectTrust.svelte";

let { transport, workspace }: { transport: Transport; workspace: Workspace } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

<AgentSetup />
<Accounts />
<ProjectTrust />
