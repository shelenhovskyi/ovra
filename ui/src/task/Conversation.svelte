<script lang="ts">
// The Conversation tab of a task's sheet (docs/specs/redesign-board.md, T2):
// the transcript in a 720 px reading column (the log runs the sheet's width),
// every burst of work folded into one line that opens to its steps and their
// output (the one the agent is in stays open while it works), "Go back to here" on
// the person's messages with its result and Undo (docs/specs/rewind.md), and the items of a
// numbered answer under it, then the person's `!` commands that have not gone
// to the agent. The questions its board holds for the person (AskCards) stand
// where they were asked, before the first message after them, and stay there
// (owner, 2026-12-09, variant A). What the agent does now sits above the composer.
// Mod+F finds words in it (find.svelte.ts), with the bar at the column's top right.

import { untrack } from "svelte";
import FindBar from "../agents/FindBar.svelte";
import { ConversationFind, findHere, listenForFind } from "../agents/find.svelte";
import ItemTasks from "../agents/ItemTasks.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { thinkingFirst } from "../agents/steps";
import Transcript from "../agents/Transcript.svelte";
import { unreadReplies } from "../agents/unread.svelte";
import { videoParts } from "../agents/video-parts";
import ScreenFrame from "../apps/ScreenFrame.svelte";
import { screens } from "../apps/screens.svelte";
import TaskLine from "../coordinator/TaskLine.svelte";
import { isApple } from "../keys/shortcut";
import Pulse from "../kit/Pulse.svelte";
import { inBackground, type Word, word, wordStatus } from "../kit/status";
import type { AgentMessage, SessionId, SessionInfo } from "../lib/protocol";
import { flashIfOpen } from "../list/open-agent";
import { projectNames } from "../list/served.svelte";
import { liveNeeds } from "../needs/live.svelte";
import { needsOf } from "../needs/queue";
import { openLink } from "../outside/links";
import type { OpenReview } from "../review/open-review.svelte";
import ReadyCard from "../review/ReadyCard.svelte";
import { useOvra } from "../shell/context";
import AskCards from "./AskCards.svelte";
import CommandRuns from "./CommandRuns.svelte";
import { taskCommands } from "./commands.svelte";
import { ENDED } from "./footer";
import type { OpenTask } from "./open-task.svelte";
import { reportAt } from "./report-at";
import type { SheetFooter } from "./sheet-footer.svelte";

let {
  task,
  session,
  agent,
  root,
  onlink,
  waits,
  onlast,
  review = null,
}: {
  task: OpenTask;
  session: SessionInfo;
  /** The agent's display name. */
  agent: string;
  /** The session's folder: files in it show relative to it. */
  root: string | null;
  onlink?: (href: string) => void;
  /** What the task waits on: its board's questions are drawn here, at the end. */
  waits?: SheetFooter;
  /** The last question was answered: the focus goes to the reply box. */
  onlast?: () => void;
  /** The task's review: once its work waits for Keep, "Ready to look at" ends the conversation. */
  review?: OpenReview | null;
} = $props();

const { transport, workspace } = useOvra();
const toolScreens = screens(transport);
$effect(() => toolScreens.load(session.id));

/** A screen's message goes into the reply box only while it is empty: it never touches what the person typed. */
function draftFromScreen(text: string): boolean {
  if (task.reply.trim()) return false;
  task.reply = text;
  return true;
}
const sessions = agentSessions(transport);
const needs = liveNeeds(transport);
const names = projectNames(transport);
/** An agent this task started: its state, as its row in the list and the side say it; null once it is gone. */
/** A started agent's name; one of another project not read yet is named by where it works. */
function startedTitle(id: SessionId): string {
  const info = sessions.byId.get(id);
  if (!info) return "a task in another project";
  const title = sessions.partTitle(id) ?? sessions.name(id);
  const where = info.project === session.project ? "" : names.name(info.project);
  return where ? `${title} · ${where}` : title;
}

/** Opens a started agent: a part here, a task of another project in that project (as its link does). */
async function openStarted(id: SessionId): Promise<void> {
  if (flashIfOpen(workspace, id)) return;
  const info = sessions.byId.get(id);
  if (info && info.project === workspace.project?.id) return workspace.openTask(id);
  const missing = await openLink(transport, workspace, { kind: "task", id }).catch(() => null);
  if (missing) task.error = "That task is gone.";
}

function agentWord(id: SessionId): Word | null {
  const info = sessions.byId.get(id);
  if (!info) return null;
  return word(
    wordStatus(info),
    sessions.reviews.get(id)?.state ?? null,
    needsOf(needs.list, id),
    false,
    false,
    inBackground(info),
  );
}
const unread = unreadReplies(transport);
/** Where the replies the person had not seen start, as this conversation opened; kept while it stays open. */
let newFrom = $state<number | null>(null);
/** The session's id alone: its info changes with each message, which is no new opening. */
const sessionId = $derived(session.id);
$effect(() => {
  const id = sessionId;
  untrack(() => {
    const seen = unread.seen(id);
    // Marks count `reacted` entries too; the transcript leaves them out.
    newFrom = unread.replies(id) > 0 && seen !== undefined ? sessions.placeAfter(id, seen) : null;
  });
  return unread.show(id);
});
// On screen, every message is seen: the row's dot goes. Behind another app the replies wait, and
// "New" goes above them when the person is back, unless a "New" line still stands above them.
$effect(() => {
  const count = task.messages?.length;
  if (count === undefined || !unread.looking) return;
  untrack(() => {
    const id = session.id;
    const seen = unread.seen(id);
    if (unread.replies(id) > 0 && seen !== undefined && !standing(newFrom, task.messages ?? []))
      newFrom = sessions.placeAfter(id, seen);
    unread.read(id, sessions.lastSeq(id) ?? count);
  });
});
/** Whether the "New" line at `from` still shows: the person wrote nothing after it. */
function standing(from: number | null, messages: readonly AgentMessage[]): boolean {
  if (from === null || from >= messages.length) return false;
  return !messages.slice(from).some((m) => m.kind === "user_text" && m.from === "person");
}
const commands = taskCommands(transport);
$effect(() => void commands.load({ session: session.id }).catch(() => {}));
const runs = $derived(commands.shown({ session: session.id }));
let picker = $state<ItemTasks>();
const starter = $derived({ agent: session.agent, account: null, model: session.model ?? null });
// A fresh report's Ready to start: the person agreed to those already, so they start with Undo, not a press.
$effect(() => void task.autoStartReady(starter));
let transcript = $state<Transcript>();
// Opened from a report the Coordinator retold: the lead's words written by then show at the top, once.
$effect(() => {
  const at = workspace.openAt;
  const messages = task.messages ?? [];
  if (!at || at.session !== session.id || !transcript || messages.length === 0) return;
  const index = reportAt(messages, at.at_ms);
  untrack(() => (workspace.openAt = null));
  if (index !== null) void transcript.showMessage(index);
});

let frame = $state<HTMLElement>();
const find = new ConversationFind(
  () => transcript?.textRoot() ?? null,
  () => transcript?.showAll(),
);
// The page around it (header, conversation, reply box) is where Mod+F finds in it.
$effect(() =>
  listenForFind(() => frame?.closest<HTMLElement>('[data-testid="centre"]') ?? frame ?? null, find, isApple()),
);
$effect(() => {
  findHere.current = find;
  return () => {
    if (findHere.current === find) findHere.current = null;
    find.close();
  };
});
// Another task's conversation: the bar starts over.
$effect(() => {
  void session.id;
  return () => find.close();
});
/** Screenshots fetched once each, by session and id, while the core still keeps them. */
const shots = new Map<string, Promise<string>>();
function shot(id: number): Promise<string> {
  const key = `${session.id}:${id}`;
  let found = shots.get(key);
  if (!found) {
    found = transport
      .call({ method: "browser.shot", params: { session: session.id, id } })
      .then(({ data }) => `data:image/png;base64,${data.png}`);
    shots.set(key, found);
  }
  return found;
}
// Every piece of the text it writes comes only while it is open here.
$effect(() => sessions.watchText(session.id));
const partial = $derived(sessions.partial.get(session.id) ?? "");
/** Nothing to show of the turn yet: it says "Thinking" where the answer will come, as the Coordinator's does. */
const thinking = $derived(thinkingFirst(session.status, session.activity, task.messages ?? [], partial !== ""));
const capacity = $derived(sessions.capacity.get(session.project));
/** A part with a lead: what its report asks under Needs you goes to the lead, never to the person (ADR 0027). */
const isPart = $derived.by(() => {
  const role = sessions.roles.get(session.id);
  return role?.kind === "worker" && !!role.coordinator;
});
/** A part that ended: its lead goes on and decides what it asked, so its questions no longer wait for the person. */
const partEnded = $derived(isPart && ENDED.has(session.status.state));
/** Places free under the agent limit; agents already in line take theirs first. */
const free = $derived(capacity ? Math.max(0, capacity.limit - capacity.working - capacity.queued) : undefined);
const questions = $derived(waits?.questions ?? []);
/** When the first question that waits was asked: its cards stand there in the conversation. */
const asksSince = $derived.by(() => {
  const times = questions.flatMap((q) => (q.at_ms === undefined ? [] : [q.at_ms]));
  return times.length > 0 ? Math.min(...times) : null;
});
/** The work waits for the person's look: the card that opens the Look window, last (owner, 2026-12-08). */
const ready = $derived(
  review !== null &&
    (waits?.box.kind === "decision" || (waits?.box.kind === "parts-review" && review.split)) &&
    review.open.length > 0 &&
    // Nothing is ready while the task or any part of it still works (as the decision bar was not).
    !review.open.some((i) => sessions.taskUndecided(i.session)),
);
</script>

<div class="conversation" data-testid="task-conversation" bind:this={frame}>
  {#if find.open}<div class="find-place"><FindBar {find} /></div>{/if}
  <!-- Another task's transcript is drawn afresh: rows kept by place would show the last task's message for a frame. -->
  {#key session.id}<Transcript
    bind:this={transcript}
    messages={task.messages ?? []}
    {agent}
    {root}
    workerName={(id) => task.workerName(id)}
    partTitle={(name) => task.partTitle(name)}
    status={session.status}
    stuck={session.stuck}
    {partial}
    onretry={task.retryTurn}
    denied={(use) => sessions.denied(session.id, use.name, use.input)}
    checkpoints={task.checkpoints}
    undone={task.undone}
    ongoback={task.goesBack ? (turn, text) => void task.goBack(turn, text) : undefined}
    onsendfrom={task.goesBack ? (turn, text) => void task.sendFrom(turn, text) : undefined}
    onundo={task.goesBack && session.can_undo_go_back && !task.busy ? () => void task.undoGoBack() : undefined}
    {onlink}
    tail={task.items.length > 0 || runs.length > 0 || thinking || ready ? after : undefined}
    waits={waits ? asks : undefined}
    waitsSince={asksSince}
    onanswer={task.canAnswer ? () => void task.answerInReply() : undefined}
    onsendanswers={(text) => void task.sendAnswers(text)}
    settled={partEnded}
    toLead={isPart}
    asksOnBoard={!isPart && task.board !== null}
    onstartitems={task.items.length > 0 && !task.itemsStarted ? () => picker?.pickAll() : undefined}
    bursts
    live={false}
    {newFrom}
    {shot}
    screen={toolScreen}
    video={(path) => videoParts(transport, workspace.project, root, path)}
    onreply={(quote, fuller) => void task.replyTo(quote, fuller)}
    asks={task.asks}
    asked={(id) => task.askedWords(id)}
    askedAt={(id) => task.askedAt(id)}
    reactionsOf={(message) => sessions.reactionsOf(session.id, message)}
    onreact={(message, emoji, on) =>
      void sessions.react(session.id, message, emoji, on).catch(() => (task.error = "Could not react. Try again."))}
    onedit={(message, text) =>
      sessions.editSent(session.id, message, text).catch(() => {
        task.error = "Could not edit the message. Try again.";
      })}
    {agentLine}
  />{/key}
  <!-- A tool server's screen under the call that brought it (MCP Apps). -->
  {#snippet toolScreen(id: string)}
    {@const found = toolScreens.of(session.id, id)}
    {#if found}<ScreenFrame screen={found} draft={draftFromScreen} />{/if}
  {/snippet}
  <!-- An agent the task started, hung under the steps that started it (owner, 2026-12-08): it opens in the centre,
       its header's chevron back to the task. A task it started in another project opens in that project. -->
  {#snippet agentLine(id: string)}
    <TaskLine
      title={startedTitle(id)}
      word={agentWord(id)}
      before="Started"
      onclick={() => void openStarted(id)}
    />
  {/snippet}
  {#snippet after()}
    {#if task.items.length > 0}{@render items()}{/if}
    {#if runs.length > 0}<CommandRuns {runs} {agent} />{/if}
    {#if thinking}
      <!-- Not read out: the answer that follows is. -->
      <div class="thinking" data-testid="task-thinking" aria-hidden="true">
        <Pulse word="Thinking" />
      </div>
    {/if}
    {#if ready && review}<ReadyCard {review} session={session.id} />{/if}
  {/snippet}
  {#snippet asks()}
    <!-- Draws nothing unless a question waits, or one skipped a moment ago still has its Undo. -->
    <AskCards {task} {session} entries={questions} {onlast} />
  {/snippet}
  {#snippet items()}
    {#key session.id}
      <ItemTasks
        bind:this={picker}
        items={task.items}
        {free}
        why={null}
        started={task.itemsStarted}
        auto={task.itemsAuto}
        onstart={(ns) => void task.startItems(ns, starter)}
        onundo={task.canUndoItems ? () => void task.undoItems() : undefined}
        onask={!ENDED.has(session.status.state) || session.resumable ? (text) => void task.askAbout(text) : undefined}
      />
    {/key}
  {/snippet}
  {#if task.wentBackLine}
    <div class="went-back" data-testid="task-went-back"><p>{task.wentBackLine}</p></div>
  {/if}
</div>

<style>
  /* The log runs the sheet's whole width, so its scroll bar sits at the sheet's
     edge and nothing scrolls inside the reading column; the text keeps to
     --read-w in the middle, as the composer does. Code, tool output and
     tables keep to it too: a longer line scrolls inside its own box (AgentText). */
  .conversation {
    --column: var(--centre-inset, calc(max(0px, (100% - var(--read-w)) / 2) + var(--sp-4)));
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
    position: relative;
    min-width: 0;
    min-height: 0;
    height: 100%;
  }
  .conversation :global(.transcript) {
    padding-inline: var(--column);
  }
  .find-place {
    position: absolute;
    top: var(--sp-2);
    right: var(--column);
    z-index: 2;
  }
  .went-back {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    padding-inline: var(--column);
    /* Under the log, outside what scrolls: its own room above the dock, which has none of its own. */
    padding-bottom: var(--sp-2);
    font: var(--t-small);
    color: var(--text-2);
  }
  .went-back p {
    margin: 0;
  }
</style>
