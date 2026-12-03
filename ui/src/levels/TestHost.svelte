<script lang="ts">
// Test-only host: a task's model and effort word, or without a task the
// plan's usage line of Settings > Agents, with the shell's context.
import type { SessionInfo } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import LevelChip from "./LevelChip.svelte";
import PlanUsage from "./PlanUsage.svelte";

let { transport, workspace, session }: { transport: Transport; workspace: Workspace; session?: SessionInfo } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

{#if session}<LevelChip {session} />{:else}<PlanUsage />{/if}
