<script lang="ts">
// Test-only host: the open task's conversation, live line and footer for
// the project's session `session`, with the shell's context and the model
// the sheet makes; with `sheet`, the whole task sheet the window opened.

import { agentSessions } from "../agents/sessions.svelte";
import { approvalQueue } from "../approvals/queue.svelte";
import { taskBoards } from "../board/boards.svelte";
import { reviewInbox } from "../inbox/reviews.svelte";
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import Conversation from "./Conversation.svelte";
import Footer from "./Footer.svelte";
import LiveLine from "./LiveLine.svelte";
import { openTask } from "./open-task.svelte";
import { SheetFooter } from "./sheet-footer.svelte";
import TaskSheet from "./TaskSheet.svelte";

let {
  transport,
  workspace,
  session,
  sheet = false,
}: { transport: Transport; workspace: Workspace; session: string; sheet?: boolean } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
// svelte-ignore state_referenced_locally
const sessions = agentSessions(transport);
let footer = $state<Footer>();
// svelte-ignore state_referenced_locally
const task = openTask(transport, {
  session: () => sessions.byId.get(session) ?? null,
  focusReply: async () => footer?.focus(),
  openFile: (path) => workspace.openFile(path, "edit"),
});
// svelte-ignore state_referenced_locally
const box = new SheetFooter(task, {
  sessions,
  approvals: approvalQueue(transport),
  boards: taskBoards(transport),
  inbox: reviewInbox(transport),
});
const info = $derived(sessions.byId.get(session));
</script>

{#if sheet}
  {#if workspace.place.sheet?.kind === "task"}<TaskSheet target={workspace.place.sheet} />{/if}
{:else if info}
  <Conversation {task} session={info} agent="Claude" root="/demo" />
  <LiveLine
    session={info}
    messages={task.messages ?? []}
    writing={false}
    root="/demo"
    disabled={task.busy}
    onstop={() => void task.interrupt(info.id)}
  />
  <Footer bind:this={footer} {task} footer={box} session={info} agent="Claude" />
{/if}
