<script lang="ts">
// Test-only host: the open task's conversation, live line and composer for
// the project's session `session`, with the shell's context and the model
// the sheet makes.

import { agentSessions } from "../agents/sessions.svelte";
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import Composer from "./Composer.svelte";
import Conversation from "./Conversation.svelte";
import LiveLine from "./LiveLine.svelte";
import { openTask } from "./open-task.svelte";

let { transport, workspace, session }: { transport: Transport; workspace: Workspace; session: string } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
// svelte-ignore state_referenced_locally
const sessions = agentSessions(transport);
let composer = $state<Composer>();
// svelte-ignore state_referenced_locally
const task = openTask(transport, {
  session: () => sessions.byId.get(session) ?? null,
  focusReply: async () => composer?.focus(),
  openFile: (path) => workspace.openFile(path, "edit"),
});
const info = $derived(sessions.byId.get(session));
</script>

{#if info}
  <Conversation {task} session={info} agent="Claude" root="/demo" />
  <LiveLine
    session={info}
    messages={task.messages ?? []}
    writing={false}
    root="/demo"
    disabled={task.busy}
    onstop={() => void task.interrupt(info.id)}
  />
  <Composer bind:this={composer} {task} session={info} agent="Claude" />
{/if}
