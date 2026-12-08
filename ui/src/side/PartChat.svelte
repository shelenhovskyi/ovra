<script lang="ts">
// One part's conversation in the side's Parts tab (docs/specs/several-projects.md,
// S3): what the part says, what it waits on (its approval, its question, its
// changes to decide on) and its reply box, as the centre shows a task, without
// the task's header: the task stays open in the centre beside it.

import { providers } from "../agents/providers.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { approvalQueue } from "../approvals/queue.svelte";
import { taskBoards } from "../board/boards.svelte";
import { sessionBrowsers } from "../browser/browser.svelte";
import { reviewInbox } from "../inbox/reviews.svelte";
import { focusLost } from "../kit/focus-lost";
import type { SessionInfo } from "../lib/protocol";
import { openReview } from "../review/open-review.svelte";
import { useOvra } from "../shell/context";
import BackgroundLine from "../task/BackgroundLine.svelte";
import Conversation from "../task/Conversation.svelte";
import Footer from "../task/Footer.svelte";
import LiveLine from "../task/LiveLine.svelte";
import { openTask } from "../task/open-task.svelte";
import { SheetFooter } from "../task/sheet-footer.svelte";

let { session }: { session: SessionInfo } = $props();

const { transport, workspace } = useOvra();
const sessions = agentSessions(transport);
const inbox = reviewInbox(transport);
const names = providers(transport);
const role = $derived(sessions.roles.get(session.id));
const agent = $derived(names.name(session.agent));
const root = $derived(role?.kind === "worker" ? role.worktree : (workspace.project?.root ?? null));
const messages = $derived(sessions.transcripts.get(session.id) ?? []);

let footerBox = $state<Footer>();
// Opened from its row in All parts: the row went, so the focus goes to this part's message box.
$effect(() => {
  if (!footerBox) return;
  const timer = setTimeout(() => {
    if (focusLost()) void footerBox?.focus();
  }, 0);
  return () => clearTimeout(timer);
});
// svelte-ignore state_referenced_locally
const task = openTask(transport, {
  session: () => session,
  focusReply: async () => footerBox?.focus(),
  openFile: (path) => workspace.openFile(path, "edit"),
});
// svelte-ignore state_referenced_locally
const waits = new SheetFooter(task, {
  sessions,
  approvals: approvalQueue(transport),
  boards: taskBoards(transport),
  inbox,
  browsers: sessionBrowsers(transport),
});
const review = $derived(openReview(inbox, session.id, (s) => sessions.transcriptOf(s)));
$effect(() => {
  const open = review;
  return () => open.close();
});
$effect(() => {
  const id = session.id;
  if (!sessions.transcripts.has(id)) void sessions.loadTranscript(id).catch(() => {});
});
</script>

<div class="chat" data-testid="part-chat" data-drop-area>
  <div class="log"><Conversation {task} {session} {agent} {root} {waits} {review} onlast={() => footerBox?.landAfterAsks()} /></div>
  <div class="dock">
    <LiveLine
      {session}
      {messages}
      writing={!!sessions.partial.get(session.id)}
      {root}
      disabled={task.busy}
      onstuckstop={() => void task.interrupt(session.id)}
      onhint={() => void footerBox?.focus()}
    />
    <!-- What it left running, as under a task: a ring that turns with nobody on a turn says what it waits for. -->
    <BackgroundLine {session} />
    <Footer bind:this={footerBox} {task} footer={waits} {session} {agent} {review} />
  </div>
</div>

<style>
  .chat {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }
  /* A step smaller than the centre's conversation (--t-side): the interface
     size inside it follows, so step rows stay a step under the text. */
  .log {
    --fs-ui: var(--fs-side);
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    overflow: auto;
    font: var(--t-side);
  }
  .dock {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: var(--sp-2);
    /* As the centre's dock (Centre.svelte): the two fields side by side sit on one line, and the
       conversation scrolls right up to the box, with no band of blank over it. */
    padding: 0 var(--pad-panel) var(--sp-2);
  }
</style>
