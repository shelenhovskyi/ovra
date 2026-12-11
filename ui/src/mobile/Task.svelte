<script lang="ts">
// A task, the way the desktop shows it: its status, its lead's plan as steps,
// any request inline with Allow and Deny, questions and what was answered
// lately, what it did (one line per run of steps), its summary when it is
// ready with Keep (and its Undo), Approve plan, its parts, a reply box and
// Stop. Always allow and Discard as on its cards; its access only with
// "Change access from the phone" (ADR 0014, amendment 2026-12-07).
import { MAIN } from "../access/levels";
import { LEVEL_NAMES } from "../access/words";
import EditSent from "../agents/EditSent.svelte";
import { partTitle } from "../agents/part-title";
import { editedMessages } from "../agents/reactions";
import { isBusy, isEnded } from "../agents/status";
import { sessionSummary } from "../agents/summary";
import TaskSummary from "../agents/TaskSummary.svelte";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { isStill, statusKind, WORD, WORD_GLYPH } from "../kit/status";
import type { AccessLevel } from "../lib/protocol";
import Icon from "../shell/Icon.svelte";
import Steps from "../task/Steps.svelte";
import Answered from "./Answered.svelte";
import ApprovalCard from "./ApprovalCard.svelte";
import Compose from "./Compose.svelte";
import { renderPhoneChat } from "./chat";
import Header from "./Header.svelte";
import { lines } from "./lines";
import Mark from "./Mark.svelte";
import PhoneReact from "./PhoneReact.svelte";
import type { Phone } from "./phone.svelte";
import { longPress } from "./press";
import QuestionCard from "./QuestionCard.svelte";
import { href } from "./route";
import Screen from "./Screen.svelte";
import TaskNote from "./TaskNote.svelte";
import { files, phrase, taskOf } from "./tasks";

let { phone, session: id }: { phone: Phone; session: string } = $props();

/** Only the latest messages; the full log is on the computer. */
const SHOWN = 60;

const session = $derived(phone.session(id));
const task = $derived(taskOf(phone, id));
const messages = $derived(phone.transcripts.get(id) ?? []);
const shown = $derived(messages.slice(-SHOWN));
const changed = $derived(task?.reviews.flatMap((r) => r.files) ?? []);
const summary = $derived(
  task?.word === "ready-for-review"
    ? sessionSummary(task.reviews.find((r) => r.session === id) ?? task.reviews[0], messages)
    : null,
);
// An ended session runs nothing: a call it never answered is not "still running".
const live = $derived(session !== undefined && !isEnded(session.status));
const workers = $derived(task?.task?.coordinator === id ? task.task.workers : []);
/** The plan shows on its lead's screen only; a part opened from it has none of its own. */
const plan = $derived(task?.task?.coordinator === id ? (task.task.steps ?? []) : []);
/** The step at hand turns while one of the task's agents works on it, not while it waits for the person. */
const planWorks = $derived(
  (task?.sessions ?? []).some((s) => {
    const info = phone.session(s);
    return !!info && isBusy(info.status) && info.status.state !== "waiting_for_approval";
  }),
);
const over = $derived(task?.word === "kept" || task?.word === "discarded" || task?.word === "no-changes");
/** Keeps that can still be taken back, while the task shows as kept. */
const undoable = $derived(
  task?.word === "kept"
    ? phone.reviews.filter((r) => task.sessions.includes(r.session) && r.state === "approved" && r.can_undo_keep)
    : [],
);
const undiscardable = $derived(
  task?.word === "discarded"
    ? phone.reviews.filter((r) => task.sessions.includes(r.session) && r.state === "rejected" && r.can_undo)
    : [],
);
/** Plan first: the plan is ready once its turn ended (docs/specs/plan-first.md). */
const planReady = $derived(!!session?.planning && live && !isBusy(session.status));
let deciding = $state(false);
/** The agent line whose quick reactions are open. */
let picking = $state<string | null>(null);
/** The person's line being edited in place. */
let editing = $state<string | null>(null);

async function decide(work: () => Promise<boolean>): Promise<void> {
  if (deciding) return;
  deciding = true;
  await work();
  deciding = false;
}
let text = $state("");
let sending = $state(false);

$effect(() => {
  if (phone.status === "open" && !phone.transcripts.has(id)) void phone.loadTranscript(id);
});

/** A part opened from its task goes back to it; a task goes back to the list. */
const back = $derived.by(() => {
  const lead = phone.tasks.find((t) => t.workers.some((w) => w.session === id))?.coordinator;
  return lead && lead !== id ? href({ screen: "task", session: lead }) : href({ screen: "tasks" });
});
const project = $derived(task?.project ? phone.project(task.project) : undefined);

async function send(): Promise<void> {
  const reply = text.trim();
  if (!reply || sending) return;
  sending = true;
  if (await phone.reply(id, reply)) text = "";
  sending = false;
}

/** Ask first, Auto and Bypass, with Edit files or Work alone only while the task has it. */
const levels = $derived(
  session?.access && !MAIN.includes(session.access) ? [...MAIN.slice(0, 1), session.access, ...MAIN.slice(1)] : MAIN,
);

function who(requestSession: string): string | undefined {
  if (!task || task.sessions.length < 2) return undefined;
  const worker = task.task?.workers.find((w) => w.session === requestSession);
  const info = phone.session(requestSession);
  return worker ? partTitle(worker.name, info) : info?.title;
}
</script>

{#snippet stop()}
  {#if session && isBusy(session.status)}
    <button type="button" class="btn sm" onclick={() => void phone.interrupt(id)}><Icon name="stop" small />Stop</button>
  {:else if session && !isEnded(session.status)}
    <button type="button" class="btn quiet sm" onclick={() => void phone.stop(id)}>Stop task</button>
  {/if}
{/snippet}

{#snippet where()}
  {#if project}<Mark projects={phone.projects} id={project.id} /><span class="where">{project.name}</span>{/if}
{/snippet}

{#snippet top()}
  <Header title={session?.title ?? "Task"} status={phone.status} retry={() => phone.retry()} {back} backLabel={where} end={stop}>
    {#snippet sub()}
      {#if session && task}
        <span class="state" data-testid="agent-state">
          <StatusGlyph {...WORD_GLYPH[task.word]} />
          <span>{WORD[task.word]}{#if task.note && task.word !== "ready-for-review"}{" · "}<TaskNote {task} />{/if}</span>
        </span>
        {#if phone.changeAccess && live && session.access}
          <select
            class="access"
            aria-label="Access"
            value={session.access}
            data-testid="phone-access"
            onchange={(e) => void phone.setAccess(id, e.currentTarget.value as AccessLevel)}
          >
            {#each levels as level (level)}<option value={level}>{LEVEL_NAMES[level]}</option>{/each}
          </select>
        {/if}
      {/if}
    {/snippet}
  </Header>
{/snippet}

{#snippet foot()}
  <Compose label="Reply" placeholder="Reply…" busy={sending} bind:value={text} onsend={() => void send()} />
{/snippet}

<Screen
  {top}
  foot={session && !isEnded(session.status) ? foot : undefined}
  stick
  start={(inner) => inner.querySelector<HTMLElement>("[data-testid=approval], [data-testid=question]")}
>
{#if session && task}
  {#if plan.length > 0}
    <div class="card plan"><Steps steps={plan} working={planWorks} {over} /></div>
  {/if}

  {#each task.asking as request (request.id)}
    <ApprovalCard {phone} {request} who={who(request.session)} />
  {/each}

  {#if task.task}
    {@const board = task.task.id}
    {#each task.questions as entry (entry.id)}
      <QuestionCard {phone} task={board} {entry} />
    {/each}
    <Answered {phone} task={board} lead={task.lead} />
  {/if}

  {#if task.word === "ready-for-review"}
    <section class="card" aria-labelledby="ready-title" data-testid="ready">
      <h2 id="ready-title">What it did</h2>
      {#if summary}
        <TaskSummary {summary} />
      {:else if task.reviews[0]?.summary}
        <p>{task.reviews[0].summary}</p>
      {/if}
      <p class="fine">+{changed.reduce((n, f) => n + f.additions, 0)} −{changed.reduce((n, f) => n + f.deletions, 0)} · {files(changed.length)}</p>
      <span class="buttons">
        <button
          type="button"
          class="btn"
          aria-disabled={deciding}
          onclick={() => void decide(() => phone.discard(task.reviews))}>Discard</button
        >
        <button
          type="button"
          class="btn primary"
          aria-disabled={deciding}
          onclick={() => void decide(() => phone.keep(task.reviews))}>Keep</button
        >
      </span>
    </section>
  {:else if undiscardable.length > 0}
    <p class="kept" role="status">
      Discarded.
      <button
        type="button"
        class="btn quiet sm"
        aria-disabled={deciding}
        onclick={() => void decide(() => phone.undoDiscard(undiscardable))}>Undo</button
      >
    </p>
  {:else if undoable.length > 0}
    <p class="kept" role="status">
      Kept in the project.
      <button type="button" class="btn quiet sm" aria-disabled={deciding} onclick={() => void decide(() => phone.undoKeep(undoable))}
        >Undo</button
      >
    </p>
  {/if}

  {#if planReady}
    <section class="card" data-testid="plan-ready">
      <p>Plan ready. Approve it to let the agent change files, or reply to change the plan.</p>
      <span class="buttons">
        <button type="button" class="btn primary" aria-disabled={deciding} onclick={() => void decide(() => phone.approvePlan(id))}
          >Approve plan</button
        >
      </span>
    </section>
  {/if}

  {#if workers.length > 0 || task.task?.failed?.length}
    <section class="group" aria-labelledby="parts-title">
      <h2 class="group-title" id="parts-title">Agents</h2>
      <ul class="island" data-testid="workers">
        {#each workers as worker (worker.session)}
          {@const info = phone.session(worker.session)}
          {@const waits = task.reviews.some((r) => r.session === worker.session)}
          {@const asks = task.asking.some((r) => r.session === worker.session)}
          <li>
            <a class="row" href={href({ screen: "task", session: worker.session })}>
              <StatusGlyph
                kind={asks ? "needs-you" : info ? statusKind(info.status, waits) : "done"}
                still={!!info && isStill(info.status)}
              />
              <span class="text">
                <span class="title" title={worker.name}>{partTitle(worker.name, info)}</span>
                <span class="note">{worker.waiting ?? (info ? phrase(info.status) : "")}</span>
              </span>
            </a>
          </li>
        {/each}
        {#each task.task?.failed ?? [] as failed (failed.name)}
          <li class="row">
            <StatusGlyph kind="failed" />
            <span class="text">
              <span class="title">{failed.name}</span>
              <span class="note">Did not start: {failed.reason}</span>
            </span>
          </li>
        {/each}
      </ul>
    </section>
  {/if}

  <ol class="log" aria-label="Conversation">
    {#if messages.length > SHOWN}<li class="steps">Earlier messages are on your computer.</li>{/if}
    {#each lines(shown, live, messages.length - shown.length) as line (line.key)}
      <li class={line.kind}>
        {#if line.kind === "agent"}
          <!-- renderPhoneChat keeps only safe tags and attributes, and no links. -->
          <div class="md" {@attach (el) => longPress(el, () => (picking = line.key))}>{@html renderPhoneChat(line.text)}</div>
          <PhoneReact
            reactions={phone.reactionsOf(id, line.message)}
            picking={picking === line.key}
            agent={session?.title}
            onreact={(emoji, on) => void phone.react(id, line.message, emoji, on)}
            onclose={() => (picking = null)}
          />
        {:else if line.kind === "you" && editing === line.key}
          <EditSent
            text={line.text}
            oncancel={() => (editing = null)}
            onsave={(text) => {
              editing = null;
              void phone.editSent(id, line.message, text);
            }}
          />
        {:else if line.kind === "you"}
          <!-- A long press on the person's own words edits them (docs/specs/edit-message.md). -->
          <span
            {@attach (el) =>
              line.message.kind === "user_text" && line.message.from === "person"
                ? longPress(el, () => (editing = line.key))
                : undefined}>{line.text}</span
          >{#if editedMessages.has(line.message)}<span class="edited">edited</span>{/if}
          <PhoneReact reactions={phone.reactionsOf(id, line.message)} agent={session?.title} mine />
        {:else if line.kind === "note"}
          <Icon name="info" small /><span>{line.text}</span>
        {:else if line.kind === "steps"}
          <!-- Commands and paths in mono, so `ls` never reads as "Is". -->
          <!-- A check only once each step has its result: one waiting for Allow is not done. -->
          {#if line.open}<StatusGlyph
              kind={session?.status.state === "waiting_for_approval" ? "needs-you" : "working"}
            /><span class="sr"
              >{session?.status.state === "waiting_for_approval" ? "Needs you: " : "Running: "}</span
            >{:else}<Icon name="check" small />{/if}<span
            >{#each line.steps as step, n (n)}{n > 0 ? ", " : ""}{step.verb}{#if step.object}{" "}<code
                  >{step.object}</code
                >{/if}{/each}{line.more > 0 ? `, ${line.more} more` : ""}</span
          >
        {:else}
          {line.text}
        {/if}
      </li>
    {/each}
  </ol>

  {#if phone.error}<p class="error" role="alert">{phone.error}</p>{/if}

{:else if phone.loaded}
  <p role="status">This task is not on your computer any more.</p>
{/if}
</Screen>

<style>
  /* The line wraps rather than cutting the command off. */
  .state {
    display: flex;
    align-items: baseline;
    gap: var(--sp-2);
    min-width: 0;
  }
  .state span {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .access {
    margin-top: var(--sp-1);
    max-width: 100%;
  }
  .where {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* Steps draw their own rows; the card gives them the sheet. */
  .plan {
    padding: var(--sp-2) var(--sp-4);
    font-size: 0.9375rem;
  }
  .card h2 {
    font: var(--t-title3);
    margin: 0;
  }
  .card p {
    margin: 0;
  }
  .buttons {
    display: flex;
    gap: var(--btn-gap);
    margin-top: var(--sp-3);
  }
  .kept {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    color: var(--text-2);
    margin: 0;
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    min-height: 56px;
    padding: var(--sp-2) var(--sp-4);
    color: var(--text);
    text-decoration: none;
  }
  .text {
    display: grid;
    min-width: 0;
  }
  .title,
  .note {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title {
    font-weight: 600;
  }
  .note {
    font: var(--t-small);
    color: var(--text-2);
  }
  .log {
    list-style: none;
    padding: 0;
    margin: var(--sp-2) 0 0;
    display: grid;
    /* A track no wider than the screen: a wide table scrolls in its own box. */
    grid-template-columns: minmax(0, 1fr);
    gap: var(--sp-3);
  }
  .log li {
    overflow-wrap: anywhere;
  }
  .you {
    justify-self: end;
    max-width: 85%;
    /* Ink over a white sheet, as on the desktop: --accent-soft over the desk reads grey. */
    background: color-mix(in srgb, var(--accent) 14%, var(--s1));
    padding: var(--sp-2) var(--sp-4);
    border-radius: var(--r-lg);
    white-space: pre-wrap;
  }
  .you:has(:global(.edit-field)) {
    width: 85%;
  }
  .edited {
    margin-left: var(--sp-2);
    color: var(--text-2);
    font-size: 0.8125rem;
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .steps,
  .note {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    color: var(--text-2);
    font: var(--t-small);
  }
  .steps code {
    font-family: var(--mono);
  }
  .steps :global(.icon),
  .note :global(.icon) {
    color: var(--text-3);
    flex: none;
  }
  .error {
    color: var(--danger);
  }
</style>
