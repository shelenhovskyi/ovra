<script lang="ts">
// The task sheet (docs/specs/redesign-board.md, T2 to T6): the frame's header
// says the task's state with Undo, Parts, Next and More; tabs for the
// conversation, the review and code of its changes, and Preview and
// Terminal while it has them; the footer holds what the task waits on. A
// part opens in the same sheet. The host mounts one per task.
import AccessChip from "../access/AccessChip.svelte";
import AgentScreen from "../agents/AgentScreen.svelte";
import { contextDrafts } from "../agents/context.svelte";
import { providers } from "../agents/providers.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { isEnded } from "../agents/status";
import { approvalQueue } from "../approvals/queue.svelte";
import { taskBoards } from "../board/boards.svelte";
import { sessionBrowsers } from "../browser/browser.svelte";
import TaskCode from "../code/TaskCode.svelte";
import { takeAsks, taskAsks } from "../code/task-asks.svelte";
import { followTaskLink, taskLink } from "../code/task-links";
import { reviewInbox } from "../inbox/reviews.svelte";
import { registerCommand } from "../keys/commands";
import { wordStatus } from "../kit/status";
import { liveNeeds } from "../needs/live.svelte";
import Next from "../needs/Next.svelte";
import { needsOf } from "../needs/queue";
import { OpenReview } from "../review/open-review.svelte";
import ReviewTab from "../review/ReviewTab.svelte";
import UndoDecision from "../review/UndoDecision.svelte";
import { ProjectServers } from "../servers/servers.svelte";
import { openTask as openSheet, sheetKey, sheetMemory } from "../sheet/memory.svelte";
import Sheet from "../sheet/Sheet.svelte";
import { useOvra } from "../shell/context";
import type { SheetTarget, TaskTab } from "../shell/workspace.svelte";
import Conversation from "./Conversation.svelte";
import Footer from "./Footer.svelte";
import { answerSource } from "./header";
import LiveLine from "./LiveLine.svelte";
import { openTask } from "./open-task.svelte";
import PartsButton from "./PartsButton.svelte";
import Preview from "./Preview.svelte";
import Rail from "./Rail.svelte";
import { planSteps, taskParts } from "./rail";
import { SheetFooter } from "./sheet-footer.svelte";
import TaskMore from "./TaskMore.svelte";
import TaskState from "./TaskState.svelte";
import { extraTabs, ownServers } from "./tabs";

let { target }: { target: Extract<SheetTarget, { kind: "task" }> } = $props();

const { transport, workspace } = useOvra();
const sessions = agentSessions(transport);
const approvals = approvalQueue(transport);
const boards = taskBoards(transport);
const inbox = reviewInbox(transport);
const names = providers(transport);
const drafts = contextDrafts(transport);
const browsers = sessionBrowsers(transport);
const servers = new ProjectServers(transport);
const needs = liveNeeds(transport);

/** The session the sheet shows: the part, or the task itself. */
const shown = $derived(target.part ?? target.session);
const info = $derived(sessions.byId.get(shown) ?? null);
const parent = $derived(sessions.byId.get(target.session) ?? null);
/** The task whose answer this item task does, so its conversation is a press away. */
const source = $derived(parent && !target.part ? answerSource(parent, sessions.byId.values()) : null);
const messages = $derived(sessions.transcripts.get(shown) ?? []);
const agent = $derived(info ? names.name(info.agent) : "The agent");
const project = $derived(workspace.project);

let footerBox = $state<Footer>();
// svelte-ignore state_referenced_locally
const task = openTask(transport, {
  session: () => info,
  focusReply: async () => footerBox?.focus(),
  openFile: (path) => workspace.openFile(path, "edit"),
});
// svelte-ignore state_referenced_locally
const waits = new SheetFooter(task, { sessions, approvals, boards, inbox });

/** One review per shown session, closed when the sheet or the part goes away. */
const review = $derived(new OpenReview(inbox, shown, () => sessions.transcripts.get(shown) ?? []));
$effect(() => {
  const open = review;
  return () => open.close();
});

$effect(() => {
  const id = shown;
  if (!sessions.transcripts.has(id)) void sessions.loadTranscript(id).catch(() => {});
});

// Servers run per copy: a part's own, else the project's checkout.
$effect(() => {
  const role = sessions.roles.get(shown);
  void servers.show(info?.project ?? null, role?.kind === "worker" ? shown : null).catch(() => {});
});
$effect(() => () => servers.dispose());

// What the Code sheet handed to this task ("Ask in this task") becomes chips in its composer.
$effect(() => {
  void taskAsks.waiting;
  const current = info;
  if (!current) return;
  for (const what of takeAsks(current.id))
    drafts.add(current.project, current.id, what).catch((err: unknown) => {
      task.error = `Could not add it: ${err instanceof Error ? err.message : String(err)}`;
    });
});

// The classic window's palette commands for the open task: they act on the session the sheet shows.
$effect(() => {
  const off = [
    registerCommand({
      id: "agents.interrupt",
      title: "Interrupt the agent's turn",
      run: () => {
        if (info && task.busyAgent) void task.interrupt(info.id);
      },
    }),
    registerCommand({
      id: "agents.stop",
      title: "Stop the agent",
      run: () => {
        if (info && !isEnded(info.status)) void task.stop(info.id);
      },
    }),
  ];
  return () => {
    for (const unregister of off) unregister();
  };
});

const parts = $derived(taskParts(sessions, approvals, target.session));
const steps = $derived(planSteps(messages));
const own = $derived(info ? ownServers(info.id, servers.unavailable ? null : (servers.list?.servers ?? [])) : []);
const hasReview = $derived(review.items.length > 0);
const more = $derived(
  info
    ? extraTabs({
        session: info.id,
        pages: browsers.of(info.id).length,
        servers: servers.unavailable ? null : (servers.list?.servers ?? []),
        terminal: info.terminal === true,
      })
    : [],
);
const shownTabs = $derived<TaskTab[]>(["conversation", ...(hasReview ? (["review", "code"] as const) : []), ...more]);
const tab = $derived(shownTabs.includes(target.tab) ? target.tab : "conversation");
const kept = $derived(review.items.find((i) => i.state === "approved" || i.state === "partly_approved") ?? null);

/** The rail has room at 1440 or with the board hidden; below that Parts sits in the header. */
let windowWidth = $state(typeof window === "undefined" ? 0 : window.innerWidth);
const wide = $derived(sheetMemory.of(sheetKey(target)).wide);
const railShown = $derived(windowWidth >= 1440 || wide);

function choose(next: TaskTab): void {
  sheetMemory.set(sheetKey(target), { tab: next });
  workspace.openSheet({ ...target, tab: next });
}

/** The tab buttons, so the arrows can move the focus along them. */
const tabButtons: Partial<Record<TaskTab, HTMLButtonElement>> = {};
/** Each sheet has its own ids: the project's Code sheet stays mounted beside it. */
const tabsId = $derived(`task-tabs-${target.session}`);

/** Left and Right (and Home, End) move between the tabs and show each, as a tab list does. */
function tabKey(event: KeyboardEvent, index: number): void {
  const last = shownTabs.length - 1;
  const to =
    event.code === "ArrowRight"
      ? index === last
        ? 0
        : index + 1
      : event.code === "ArrowLeft"
        ? index === 0
          ? last
          : index - 1
        : event.code === "Home"
          ? 0
          : event.code === "End"
            ? last
            : null;
  const next = to === null ? undefined : shownTabs[to];
  if (!next) return;
  event.preventDefault();
  choose(next);
  tabButtons[next]?.focus();
}

function openPart(part: string | undefined): void {
  workspace.openSheet({ kind: "task", session: target.session, tab: "conversation", part });
}

/** The folder the shown session works in, for its links. */
function folder(): string | null {
  const role = sessions.roles.get(shown);
  return role?.kind === "worker" ? role.worktree : (project?.root ?? null);
}

function onlink(href: string): void {
  const changed = review.list.files.map((f) => f.file.path);
  followTaskLink(workspace, shown, taskLink(href, project?.root ?? null, folder(), changed), (url) => {
    void transport.call({ method: "open.url", params: { url } }).catch(() => {});
  });
}

const TAB_LABEL: Record<TaskTab, string> = {
  conversation: "Conversation",
  review: "Review",
  code: "Code",
  preview: "Preview",
  terminal: "Terminal",
};
</script>

<svelte:window bind:innerWidth={windowWidth} />

{#snippet rail()}
  <Rail {parts} {steps} current={target.part} onpart={openPart} />
{/snippet}

<Sheet
  label={info?.title ?? parent?.title ?? "Task"}
  panel={{ id: `${tabsId}-panel`, tab: `${tabsId}-${tab}` }}
  side={railShown && (parts.length > 0 || steps.length > 0) ? rail : undefined}
>
  {#snippet title()}
    {info?.title ?? parent?.title ?? "Task"}
  {/snippet}
  {#snippet actions()}
    {#if info}
      <TaskState
        info={{
          status: wordStatus(info),
          statusSince: info.status_since_ms,
          review: review.items[0] ?? null,
          approval: waits.box.kind === "approval" ? waits.box.request : null,
          question: waits.box.kind === "question" ? waits.box.entry : null,
          failed: task.signedOut !== null || task.setupFailed,
          setupFailed: task.signedOut === null && task.setupFailed,
          // The same word as the task's card: what waits, from the Needs you list.
          needs: needsOf(needs.list, target.session),
        }}
        repos={review.list.repos.flatMap((r) => (r.name ? [r.name] : []))}
      />
      <AccessChip session={info} />
      <UndoDecision {review} />
      {#if parts.length > 0 && !railShown}<PartsButton {parts} current={target.part} onpart={openPart} />{/if}
      <Next />
      <TaskMore session={info} {messages} {agent} {kept} tabs={more} onarchived={() => workspace.closeSheet()} />
    {/if}
  {/snippet}
  {#snippet tabs()}
    <div class="tabs">
      {#if target.part && parent}
        <button type="button" class="btn quiet sm" onclick={() => openPart(undefined)}>Whole task</button>
      {:else if source}
        <button
          type="button"
          class="btn quiet sm from"
          title="Open the task whose answer this comes from"
          onclick={() => openSheet(workspace, source.id)}>From “<span class="from-name">{source.title}</span>”</button
        >
      {/if}
      <div class="tablist" role="tablist" aria-label="Task">
        {#each shownTabs as each, index (each)}
          <button
            type="button"
            role="tab"
            class="tab"
            id="{tabsId}-{each}"
            aria-selected={each === tab}
            aria-controls="{tabsId}-panel"
            tabindex={each === tab ? 0 : -1}
            data-testid="task-tab-{each}"
            bind:this={tabButtons[each]}
            onkeydown={(event) => tabKey(event, index)}
            onclick={() => choose(each)}>{TAB_LABEL[each]}</button
          >
        {/each}
      </div>
    </div>
  {/snippet}
  {#snippet body()}
    {#if !info}
      <p class="gone">This task is no longer listed.</p>
    {:else if tab === "review"}
      <ReviewTab {review} />
    {:else if tab === "code"}
      <div class="fill"><TaskCode session={info.id} /></div>
    {:else if tab === "preview"}
      <Preview session={info} servers={own} />
    {:else if tab === "terminal"}
      <AgentScreen session={info.id} ended={isEnded(info.status)} {agent} />
    {:else}
      <Conversation {task} session={info} {agent} root={folder()} {onlink} />
    {/if}
  {/snippet}
  {#snippet footer()}
    {#if info}
      <LiveLine
        session={info}
        {messages}
        writing={false}
        root={folder()}
        disabled={task.busy}
        onstop={() => void task.interrupt(info.id)}
      />
      <Footer bind:this={footerBox} {task} footer={waits} session={info} {agent} {review} {onlink} />
    {/if}
  {/snippet}
</Sheet>

<style>
  .tabs,
  .tablist {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
  }
  .tabs {
    overflow-x: auto;
  }
  .from {
    min-width: 0;
    max-width: calc(var(--sp-16) * 4);
  }
  .from-name {
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .tab {
    padding: var(--sp-2) var(--sp-3);
    border: 0;
    border-bottom: 2px solid transparent;
    background: none;
    color: var(--text-2);
    font: inherit;
  }
  .tab[aria-selected="true"] {
    border-bottom-color: var(--accent);
    color: var(--text);
  }
  /* Forced colours draw the transparent line under every tab: only the chosen one keeps it. */
  @media (forced-colors: active) {
    .tab {
      border-bottom-color: Canvas;
    }
    .tab[aria-selected="true"] {
      border-bottom-color: Highlight;
    }
  }
  .fill {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }
  .gone {
    margin: 0;
    color: var(--text-2);
  }
</style>
