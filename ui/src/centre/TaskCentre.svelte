<script lang="ts">
// One task in the centre (docs/specs/redesign-list.md, track CT): the header
// says its title and its state in words (the same word as its row), with Stop
// while the agent works and More (Undo, Commit…, Access, Details with the
// repositories it changes); the model is in the reply box; "From your message" goes back to the person's line in the Coordinator
// conversation that started it; "Changes N" at the top right opens the side on its changes (or its
// activity before it has any). The conversation scrolls under it; the dock
// holds what the task waits on now (the boxes of task/footer.ts). After a
// decision the task settles in place: it stays here, with its result line,
// until the person leaves it, even when it leaves the list meanwhile.
import AccessChip from "../access/AccessChip.svelte";
import { BYPASS_MARK } from "../access/words";
import { contextDrafts } from "../agents/context.svelte";
import { providers } from "../agents/providers.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { isBusy, isEnded } from "../agents/status";
import { approvalQueue } from "../approvals/queue.svelte";
import { taskBoards } from "../board/boards.svelte";
import { sessionBrowsers } from "../browser/browser.svelte";
import TryIt from "../browser/TryIt.svelte";
import { takeAsks, taskAsks } from "../code/task-asks.svelte";
import { followTaskLink, taskLink } from "../code/task-links";
import { coordinatorThread, startedBy } from "../coordinator/thread.svelte";
import { reviewInbox } from "../inbox/reviews.svelte";
import { registerCommand } from "../keys/commands";
import { taskInBackground, taskStatus, waitingFor } from "../kit/status";
import type { SessionInfo } from "../lib/protocol";
import { liveNeeds } from "../needs/live.svelte";
import { needsOf } from "../needs/queue";
import { openReview } from "../review/open-review.svelte";
import { splitParts } from "../review/parts";
import UndoDecision, { undoDecision } from "../review/UndoDecision.svelte";
import { ProjectServers } from "../servers/servers.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import type { SideTab } from "../shell/workspace.svelte";
import { changesSide } from "../side/changes-width";
import { changeCount } from "../side/model";
import AfterLine from "../task/AfterLine.svelte";
import BackgroundLine from "../task/BackgroundLine.svelte";
import Conversation from "../task/Conversation.svelte";
import Footer from "../task/Footer.svelte";
import { headerState } from "../task/header";
import LiveLine from "../task/LiveLine.svelte";
import { openTask } from "../task/open-task.svelte";
import PreviewLine from "../task/PreviewLine.svelte";
import PrLine from "../task/PrLine.svelte";
import { taskPages } from "../task/pages";
import Steps from "../task/Steps.svelte";
import { SheetFooter } from "../task/sheet-footer.svelte";
import TaskMore from "../task/TaskMore.svelte";
import TaskState from "../task/TaskState.svelte";
import { extraTabs } from "../task/tabs";
import { peeking, peekOutside, peeks } from "../viewers/peek.svelte";
import Centre from "./Centre.svelte";
import { cornerButton } from "./corner";

let { session }: { session: string } = $props();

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
const coordinator = coordinatorThread(transport);

/** The last word on the task: it stays on screen when the task leaves the list (settle in place). */
let last = $state<SessionInfo | null>(null);
const listed = $derived(sessions.byId.get(session) ?? null);
$effect.pre(() => {
  if (listed) last = listed;
  else if (last && last.id !== session) last = null;
});
const info = $derived(listed ?? (last?.id === session ? last : null));
/** The task and its parts: a part still at work keeps the task Working, as its row in the list. */
const all = $derived(info ? [info, ...sessions.workers(session).flatMap((id) => sessions.byId.get(id) ?? [])] : []);
const role = $derived(sessions.roles.get(session));
/** Every review of the task decided: its plan is over, every step done (as its row's "4/4"). */
const over = $derived.by(() => {
  const mine = inbox.items.filter((i) => all.some((s) => s.id === i.session));
  return mine.length > 0 && mine.every((i) => i.state === "approved" || i.state === "rejected");
});
/** The task a part belongs to, so the part's page can go back to it. */
const whole = $derived(
  role?.kind === "worker" && role.coordinator ? (sessions.byId.get(role.coordinator) ?? null) : null,
);
const messages = $derived(sessions.transcripts.get(session) ?? []);
// Where the back chevron goes: the person's line in the Coordinator conversation that started this task.
$effect(() => {
  if (info) coordinator.watch(info.project);
});
const fromLine = $derived(info ? startedBy(coordinator.entries(info.project), session) : null);
const agent = $derived(info ? names.name(info.agent) : "The agent");
const project = $derived(workspace.project);

let footerBox = $state<Footer>();
// svelte-ignore state_referenced_locally
const task = openTask(transport, {
  session: () => info,
  focusReply: async () => footerBox?.focus(),
  openFile: (path) => workspace.openFile(path, "edit"),
});
// "Go back to here" under the person's messages (docs/specs/checkpoints.md): the turns that can be set back.
$effect(() => task.watchCheckpoints());
// svelte-ignore state_referenced_locally
const waits = new SheetFooter(task, { sessions, approvals, boards, inbox, browsers });
/** What waits that the footer itself shows and answers: the header does not say it again. */
const SAID_BELOW: ReadonlySet<string> = new Set(["approval", "site", "parts-ask", "decision", "parts-review"]);

/** One review per task shown, closed when the page or the task goes away. */
const review = $derived(
  openReview(inbox, session, (s) => sessions.transcriptOf(s), splitParts(sessions, inbox, session)),
);
$effect(() => {
  const open = review;
  return () => open.close();
});

/** The task's state in its header, and the word it reads as. */
const stateInfo = $derived({
  status: taskStatus(all),
  background: taskInBackground(all),
  waitingFor: waitingFor(all),
  statusSince: info?.status_since_ms,
  review: review.items[0] ?? null,
  approval: waits.box.kind === "approval" ? waits.box.request : null,
  question: waits.box.kind === "question" ? waits.box.entry : null,
  failed: task.signedOut !== null || task.setupFailed,
  setupFailed: task.signedOut === null && task.setupFailed,
  planWait: info?.plan_wait_ms ?? null,
  waitRetry: info?.wait_retry === true,
  // The same word as the task's row: what waits, from the Needs you list.
  needs: needsOf(needs.list, session),
});
const stateWord = $derived(headerState({ ...stateInfo, now: Date.now() }).word);
/** The lead's plan (ADR 0028), read as all done once the work is kept or discarded. */
const plan = $derived(role?.kind === "coordinator" && role.steps?.length ? role.steps : null);
/**
 * The step being worked on (else the next one): while the task works, also on what it left running,
 * the header names it in place of "Working", one line, not a state line over a step line (owner, 2026-12-08).
 */
const onStep = $derived.by(() => {
  const working = !over && (stateWord === "working" || stateWord === "background");
  const now = working
    ? (plan?.find((step) => step.state === "now") ?? plan?.find((step) => step.state === "next"))
    : undefined;
  if (!plan || !now) return null;
  return { text: now.text, done: plan.filter((step) => step.state === "done").length, total: plan.length };
});
/** The plan's list, open from the header's step line or its own. */
let stepsOpen = $state(false);
const stepsId = $props.id();

$effect(() => {
  const id = session;
  if (!sessions.transcripts.has(id)) void sessions.loadTranscript(id).catch(() => {});
});

// Servers run per copy: a part's own, else the project's checkout. More offers Preview while one runs.
// Keyed by strings: `info` is a new object at every step the agent takes.
const serversProject = $derived(info?.project ?? null);
const serversDir = $derived(role?.kind === "worker" ? session : null);
$effect(() => {
  void servers.show(serversProject, serversDir).catch(() => {});
});
$effect(() => () => servers.dispose());

// What the project's code handed to this task ("Ask in this task") becomes chips in its composer.
$effect(() => {
  void taskAsks.waiting;
  const current = info;
  if (!current) return;
  for (const what of takeAsks(current.id))
    drafts.add(current.project, current.id, what).catch((err: unknown) => {
      task.error = `Could not add it: ${err instanceof Error ? err.message : String(err)}`;
    });
});

// The palette's commands for the open task.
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

/** The web pages the task made, shown in Preview without a server. */
const sitePages = $derived(taskPages([session, ...sessions.workers(session)], inbox.items));
const more = $derived(
  info
    ? extraTabs({
        session: info.id,
        pages: browsers.of(info.id).length,
        servers: servers.unavailable ? null : (servers.list?.servers ?? []),
        terminal: info.terminal === true,
        sites: sitePages.length,
      })
    : [],
);
/** Access, Undo and Commit… wait in More: the header is the title and its state. */
let accessOpen = $state(false);
/** The reply box shows, and says the task's access under its field: the header says it no more. */
let composed = $state(false);
let accessLabel = $state("");
/** Where the access choices open, under More; inside the page, so Undo finds its decision bar. */
let anchor = $state<HTMLElement>();
const undoKept = $derived(review.undoable.some((i) => i.state === "approved"));
const first = $derived([
  review.undoable.length > 0 && {
    label: undoKept ? "Undo Keep" : "Undo Discard",
    run: () => void undoDecision(review, anchor),
  },
  review.undoable.length > 0 &&
    undoKept && {
      label: "Commit…",
      run: () => workspace.setSide({ open: true, tab: "changes", scope: "project" }),
    },
  accessLabel !== "" && { label: `${accessLabel}…`, run: () => (accessOpen = true) },
]);
const kept = $derived(review.items.find((i) => i.state === "approved" || i.state === "partly_approved") ?? null);
/** Stop ends the agent's step; the task then waits for the person's reply. */
const stoppable = $derived(info !== null && isBusy(info.status) && info.status.state !== "queued");
// A split task's changes are its parts': counted as the side's Changes tab counts them.
const opener = $derived(
  cornerButton(changeCount([session, ...sessions.workers(session)], inbox.items), workspace.side),
);

/** The folder the task works in, for its links. */
function folder(): string | null {
  return role?.kind === "worker" ? role.worktree : (project?.root ?? null);
}

function onlink(href: string): void {
  const files = review.list.files.map((f) => ({
    path: f.file.path,
    session: f.item.session,
    kept: f.item.state === "approved" || f.item.state === "partly_approved",
    item: f.item.id,
  }));
  const link = taskLink(href, project?.root ?? null, folder(), files);
  const openUrl = (url: string) => void transport.call({ method: "open.url", params: { url } }).catch(() => {});
  if (link?.kind === "outside") {
    peekOutside(transport, link.path, link.line);
    return;
  }
  const beside = () => followTaskLink(workspace, session, link, openUrl);
  // With the side closed, a file shows over the conversation (viewers/peek.svelte.ts).
  const id = workspace.project?.id;
  if (!link || link.kind === "web" || !id || !peeks(workspace)) {
    beside();
    return;
  }
  const path = link.path;
  const item =
    link.kind === "changed" ? files.find((f) => f.path === path && f.session === link.session && !f.kept)?.item : null;
  peeking.show({
    path,
    line: link.kind === "project" ? link.line : null,
    read: item
      ? async () => (await transport.call({ method: "review.file", params: { id: item, path } })).data
      : async () => (await transport.call({ method: "fs.read_file", params: { project: id, path } })).data,
    ...(item ? {} : { project: id }),
    beside,
  });
}

function show(tab: SideTab): void {
  const side = workspace.side;
  // The changes open as wide as they open from Show changes (side/changes-width.ts).
  if (tab === "changes" && !(side.open && side.tab === "changes")) workspace.setSide(changesSide());
  // The task's own activity, even when the side last showed the project (a file opened beside).
  else if (tab === "activity" && !(side.open && side.tab === "activity"))
    workspace.setSide({ open: true, tab, scope: "task" });
  else workspace.toggleSide(tab);
}
</script>

{#if !info}
  <Centre label="Task" place={session}>
    {#snippet body()}
      <p class="gone">This task is no longer listed.</p>
    {/snippet}
  </Centre>
{:else}
  <Centre label={info.title} place={session}>
    {#snippet trail()}
      <!-- One step back, as a chevron: to the task a part belongs to, else to the person's line in the Coordinator
           conversation that started the task (or its page). The header's column is narrow; the title keeps it. -->
      {#if whole}
        {@const up = whole}
        <button
          type="button"
          class="btn quiet icon sm"
          aria-label={`Back to ${up.title}`}
          title={`Back to ${up.title}`}
          data-testid="crumb-task"
          onclick={() => workspace.openTask(up.id)}><Icon name="chevron-left" small /></button
        >
      {:else}
        {@const back = fromLine ? "Back to your message in the Coordinator conversation" : "Back to the Coordinator"}
        <button
          type="button"
          class="btn quiet icon sm"
          aria-label={back}
          title={back}
          data-testid="crumb-coordinator"
          onclick={() => (fromLine ? coordinator.show(workspace, fromLine.id) : workspace.openCoordinator())}
          ><Icon name="chevron-left" small /></button
        >
      {/if}
    {/snippet}
    {#snippet actions()}
      {#if stoppable}
        <button
          type="button"
          class="btn sm stop"
          title="Stops this step; you can reply"
          disabled={task.busy}
          data-testid="task-stop"
          onclick={() => void task.interrupt(info.id)}><Icon name="stop" small /><span class="label">Stop</span></button
        >
      {/if}
      <TaskMore
        session={info}
        actions={first}
        repos={review.list.repos.flatMap((r) => (r.name ? [r.name] : []))}
        {messages}
        {agent}
        {kept}
        tabs={more}
        onarchived={() => workspace.openCoordinator()}
        onshow={show}
      />
      <span class="anchor" bind:this={anchor}
        ><AccessChip
          session={info}
          look={composed ? "none" : "differs"}
          bind:open={accessOpen}
          bind:label={accessLabel}
        /></span
      >
    {/snippet}
    {#snippet meta()}
      <TaskState
        said={SAID_BELOW.has(waits.box.kind)}
        info={stateInfo}
        step={onStep}
        bind:open={stepsOpen}
        controls={`${stepsId}-steps`}
      />
      <!-- Ovra kept it itself: Undo stands beside "Kept automatically", not only in More (DYS-1),
           and beside "Discarded", where Discard's own line says it is; while the task still works
           or asks, no word says what it would undo, and More has it. -->
      {#if (stateWord === "kept" && review.undoable.some((i) => i.auto_kept)) || (stateWord === "discarded" && review.undoable.length > 0)}<UndoDecision
          {review}
          commit={false}
        />{/if}
      <!-- Nothing asks at Bypass: said in red where the task is read, and one press away from changing it. -->
      {#if info.access === "bypass"}
        <button type="button" class="bypass" title={BYPASS_MARK} data-testid="task-bypass" onclick={() => (accessOpen = true)}
          ><Icon name="shield-alert" small /><span class="label">Bypass</span></button
        >
      {/if}
      <!-- A lead runs in the folder but its parts change copies: only a task that changes the folder itself says so. -->
      {#if info.mode === "direct" && role?.kind !== "coordinator"}
        <span class="folder" data-testid="task-in-folder" title="This task changes your project folder itself, not a copy"
          ><Icon name="folder" small /><span class="label">In your folder</span></span
        >
      {/if}
    {/snippet}
    {#snippet corner()}
      <!-- The side panel's switch, as in editors: it opens on the changes, beside Files, Terminal and the rest. -->
      <button
        type="button"
        class="btn icon panel"
        aria-expanded={opener.open}
        aria-label={`${opener.label}${opener.count !== null ? ` ${opener.count}` : ""}, side panel`}
        title="Side panel: changes, files, terminal and more"
        class:away={opener.open}
        data-testid="centre-side"
        onclick={() => show(opener.tab)}
        ><Icon name="panel-right" />{#if opener.count !== null}<span class="count" aria-hidden="true"
            >{opener.count}</span
          >{/if}</button
      >
    {/snippet}
    {#snippet body()}
      {#if plan}
        <!-- The plan above the conversation, which scrolls below it on its own. One turning
             ring on the page: where the header names the step, the list's ring turns only
             while it is opened, and the header's then stands still (TaskState). -->
        <div class="planned">
          <Steps
            steps={plan}
            working={isBusy(taskStatus(all)) && (onStep !== null || (stateWord !== "working" && stateWord !== "background"))}
            {over}
            line={onStep === null}
            bind:open={stepsOpen}
            listId={`${stepsId}-steps`}
          />
          <Conversation {task} session={info} {agent} root={folder()} {onlink} {waits} {review} onlast={() => footerBox?.landAfterAsks()} />
        </div>
      {:else}
        <Conversation {task} session={info} {agent} root={folder()} {onlink} {waits} {review} onlast={() => footerBox?.landAfterAsks()} />
      {/if}
    {/snippet}
    {#snippet dock()}
      <LiveLine
        session={info}
        {messages}
        writing={!!sessions.partial.get(info.id)}
        root={folder()}
        disabled={task.busy}
        onstuckstop={() => void task.interrupt(info.id)}
        onhint={() => void footerBox?.focus()}
      />
      <BackgroundLine session={info} />
      {#if waits.box.kind === "decision"}
        <!-- The project's servers on these changes, one press before Keep or Discard. -->
        {#key waits.box.review.session}
          <TryIt project={info.project} session={waits.box.review.session} />
        {/key}
      {/if}
      {#if waits.box.kind !== "decision"}
        <PreviewLine
          session={info}
          servers={servers.unavailable ? null : (servers.list?.servers ?? null)}
          pages={sitePages}
        />
      {:else if sitePages.length > 0}
        <!-- The pages it made, one press before Keep or Discard, as Try it for servers. -->
        <PreviewLine session={info} servers={null} pages={sitePages} />
      {/if}
      {#key info.id}<AfterLine session={info} />{/key}
      <PrLine {task} />
      <Footer bind:this={footerBox} bind:composed {task} footer={waits} session={info} {agent} {review} {onlink} />
    {/snippet}
  </Centre>
{/if}

<style>
  /* Warm: no copy stands between this task and the person's files. */
  /* Where it works, not a state: in the quiet colour, with a folder (owner, 2026-12-04, design-leads 2A). */
  .folder {
    display: inline-flex;
    gap: var(--sp-1);
    align-items: center;
    color: var(--text-2);
    white-space: nowrap;
  }
  /* Red: the loosest level there is, and it never asks. */
  .bypass {
    display: inline-flex;
    gap: var(--sp-1);
    align-items: center;
    padding: 0;
    border: 0;
    background: none;
    color: var(--danger);
    font: inherit;
    white-space: nowrap;
    cursor: pointer;
  }
  /* The access choices open from here, right under More. */
  .anchor {
    position: relative;
    align-self: flex-end;
    width: 0;
  }
  /* The open side has the same tabs and its own close: the button waits out of sight, where the focus comes back to. */
  .away {
    visibility: hidden;
  }
  .panel {
    position: relative;
  }
  /* The number of changes rides on the switch as a badge. */
  .count {
    position: absolute;
    top: calc(-1 * var(--sp-1));
    right: calc(-1 * var(--sp-1));
    min-width: 16px;
    height: 16px;
    padding: 0 var(--sp-1);
    font: var(--t-caption);
    line-height: 16px;
    text-align: center;
    color: var(--text);
    background: var(--s3);
    border-radius: var(--r-pill);
    font-variant-numeric: tabular-nums;
  }
  .gone {
    margin: 0;
    padding: var(--sp-6) var(--centre-inset);
    color: var(--text-2);
  }
  .planned {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .planned > :global(.conversation) {
    flex: 1 1 0;
  }
  /* A short window (a laptop at 200% zoom): the steps take at most a third
     of the body and scroll on their own, so the conversation and its cards
     stay readable under them. */
  @media (max-height: 520px) {
    .planned > :global(:first-child:not(.conversation)) {
      flex: none;
      max-height: 33%;
      overflow-y: auto;
    }
  }
</style>
