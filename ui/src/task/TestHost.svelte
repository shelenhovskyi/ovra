<script lang="ts">
// Test-only host: the open task's conversation, live lines and footer for
// the project's session `session`, with the shell's context and the model
// the centre makes.

import { agentSessions } from "../agents/sessions.svelte";
import { approvalQueue } from "../approvals/queue.svelte";
import { taskBoards } from "../board/boards.svelte";
import { sessionBrowsers } from "../browser/browser.svelte";
import { reviewInbox } from "../inbox/reviews.svelte";
import type { ServerInfo } from "../lib/protocol/servers";
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import AfterLine from "./AfterLine.svelte";
import BackgroundLine from "./BackgroundLine.svelte";
import Conversation from "./Conversation.svelte";
import Footer from "./Footer.svelte";
import LiveLine from "./LiveLine.svelte";
import { openTask } from "./open-task.svelte";
import PreviewLine from "./PreviewLine.svelte";
import PrLine from "./PrLine.svelte";
import { SheetFooter } from "./sheet-footer.svelte";

let {
  transport,
  workspace,
  session,
  servers = null,
}: { transport: Transport; workspace: Workspace; session: string; servers?: ServerInfo[] | null } = $props();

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
  browsers: sessionBrowsers(transport),
});
const info = $derived(sessions.byId.get(session));
</script>

{#if info}
  <Conversation {task} session={info} agent="Claude" root="/demo" waits={box} onlast={() => footer?.landAfterAsks()} />
  <LiveLine
    session={info}
    messages={task.messages ?? []}
    writing={false}
    root="/demo"
    disabled={task.busy}
    onstop={() => void task.interrupt(info.id)}
  />
  <BackgroundLine session={info} />
  <PreviewLine session={info} {servers} />
  <AfterLine session={info} />
  <PrLine {task} />
  <Footer bind:this={footer} {task} footer={box} session={info} agent="Claude" />
{/if}
