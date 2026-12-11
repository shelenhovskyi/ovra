<script lang="ts">
// Test-only host: a task's model and effort word, the new-task box's run
// settings, or else the plan's usage line of Settings > Agents, with the shell's context.
import type { Composer } from "../home/new-task.svelte";
import type { SessionInfo } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import LevelChip from "./LevelChip.svelte";
import PlanUsage from "./PlanUsage.svelte";
import RunSettings from "./RunSettings.svelte";

let {
  transport,
  workspace,
  session,
  composer,
  running,
}: { transport: Transport; workspace: Workspace; session?: SessionInfo; composer?: Composer; running?: string } =
  $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

{#if session}<LevelChip {session} {running} />{:else if composer}<RunSettings {composer} />{:else}<PlanUsage account="default" />{/if}
