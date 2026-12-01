<script lang="ts">
// The task sheet's footer (docs/specs/redesign-board.md, T4b): the one box
// the task waits on (footer.ts), drawn here. After an answer the same place
// holds a result line that takes the focus and keeps the box's height, so
// nothing that can be pressed lands where a decision button was (ROUND-3
// rule 1). The composer stays under the boxes that still take a message.
import PlanBar from "../agents/PlanBar.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { claudeAccounts } from "../agents/setup/claude-accounts.svelte";
import { signInCommand } from "../agents/setup/claude-texts";
import WorkerSetup from "../agents/WorkerSetup.svelte";
import { describeTool } from "../approvals/describe";
import { approvalQueue } from "../approvals/queue.svelte";
import { taskBoards } from "../board/boards.svelte";
import { reviewInbox } from "../inbox/reviews.svelte";
import TaskDecision from "../inbox/TaskDecision.svelte";
import ResultLine from "../kit/ResultLine.svelte";
import type { Decision, PermissionRequest, SessionInfo } from "../lib/protocol";
import type { BoardEntry } from "../lib/protocol/board";
import { useOvra } from "../shell/context";
import Composer from "./Composer.svelte";
import { DECIDES, type FooterKind, WITH_COMPOSER } from "./footer";
import type { OpenTask } from "./open-task.svelte";
import type { SheetFooter } from "./sheet-footer.svelte";

let {
  task,
  footer,
  session,
  agent,
  onlink,
}: {
  task: OpenTask;
  footer: SheetFooter;
  session: SessionInfo;
  agent: string;
  onlink?: (href: string) => void;
} = $props();

const { transport, workspace } = useOvra();
const sessions = agentSessions(transport);
const approvals = approvalQueue(transport);
const boards = taskBoards(transport);
const inbox = reviewInbox(transport);
const accounts = claudeAccounts(transport);

let composer = $state<Composer>();
let answer = $state("");
/** The height of the last box whose buttons decided something: a result line keeps it. */
let decided = $state(0);
let boxEl = $state<HTMLDivElement>();
/** The kind on screen, measured before the next one replaces it. */
let drawn: FooterKind | null = null;

const box = $derived(footer.box);
$effect.pre(() => {
  const kind = box.kind;
  if (boxEl && drawn !== null && drawn !== kind && DECIDES.has(drawn)) decided = boxEl.offsetHeight;
  drawn = kind;
});

/** The part whose copy could not be prepared, with its setup. */
const failedSetup = $derived(
  [session.id, ...sessions.workers(session.id)]
    .map((id) => {
      const role = sessions.roles.get(id);
      return { id, setup: role?.kind === "worker" ? role.setup : null };
    })
    .find((part) => part.setup?.failed),
);

export function focus(): void {
  composer?.focus();
}

async function allow(request: PermissionRequest, decision: Decision): Promise<void> {
  if (await approvals.answer(request.id, decision)) footer.answer(decision === "allow" ? "Allowed." : "Denied.");
}

async function reply(entry: BoardEntry, text: string): Promise<void> {
  const body = text.trim();
  if (!task.board || !body) return;
  await task.run(() => boards.answer(task.board as string, entry.id, body));
  if (!task.error) {
    answer = "";
    footer.answer(`Answered: ${body}`);
  }
}

function copy(value: string): void {
  navigator.clipboard?.writeText(value).catch(() => {});
}
</script>

<footer class="footer" data-testid="task-footer" data-box={box.kind}>
  <div class="box" bind:this={boxEl}>
    {#if box.kind === "result"}
      <div class="result" style:min-height={decided ? `${decided}px` : null}><ResultLine text={box.text} /></div>
    {:else if box.kind === "approval"}
      {@const summary = describeTool(box.request.tool, box.request.input, box.request.call)}
      <div class="card waits" role="group" aria-label="Wants approval" data-testid="task-approval">
        <p class="ask">
          {agent} wants to {summary.action.charAt(0).toLowerCase()}{summary.action.slice(1)}
        </p>
        {#if box.request.reason}<p class="line">{box.request.reason.text}</p>{/if}
        <span class="buttons">
          <button type="button" class="btn" onclick={() => void allow(box.request, "deny")}>Deny</button>
          <button type="button" class="btn primary" onclick={() => void allow(box.request, "allow")}>Allow</button>
        </span>
        {#if approvals.error}<p class="error" role="alert">{approvals.error}</p>{/if}
      </div>
    {:else if box.kind === "question"}
      {@const entry = box.entry}
      {@const body = entry.body.kind === "question" ? entry.body : null}
      <form
        class="card waits"
        aria-label="Asks you"
        data-testid="task-question"
        onsubmit={(event) => {
          event.preventDefault();
          void reply(entry, answer);
        }}
      >
        <p class="ask">{body?.text ?? ""}</p>
        {#if body?.options?.length}
          <span class="buttons options">
            {#each body.options as option, i (i)}
              <button
                type="button"
                class="btn"
                class:primary={body.recommended === i}
                title={body.recommended === i ? body.reason : undefined}
                disabled={task.busy}
                onclick={() => void reply(entry, option)}>{option}</button
              >
            {/each}
          </span>
        {/if}
        <span class="buttons">
          <label for="task-answer" class="visually-hidden">Answer</label>
          <input id="task-answer" class="field" placeholder="Answer in your words" bind:value={answer} />
          <button type="submit" class="btn" disabled={task.busy || !answer.trim()}>Answer</button>
        </span>
      </form>
    {:else if box.kind === "signed-out"}
      {@const command = signInCommand(accounts.state(session.account)?.account.config_dir ?? null)}
      <div class="card" role="alert" data-testid="task-signed-out">
        <p class="ask">{accounts.name(session.account)} account signed out</p>
        <p class="line">Sign in from a terminal, then send your message again:</p>
        <p class="command">
          <code>{command}</code>
          <button type="button" class="btn quiet sm" onclick={() => copy(command)}>Copy</button>
        </p>
      </div>
    {:else if box.kind === "setup-failed" && failedSetup}
      <WorkerSetup session={failedSetup.id} setup={failedSetup.setup} />
    {:else if box.kind === "decision"}
      <TaskDecision
        {inbox}
        item={box.review}
        onreviews={() => workspace.openSheet({ kind: "task", session: session.id, tab: "review" })}
      />
    {:else if box.kind === "plan"}
      <PlanBar working={false} disabled={task.busy} onapprove={() => void task.approvePlan()} />
    {:else if box.kind === "resume"}
      <form
        class="card"
        data-testid="task-resume"
        onsubmit={(event) => {
          event.preventDefault();
          void task.resume();
        }}
      >
        {#if box.interrupted}
          <span class="buttons spread">
            <p class="line">Stopped when Ovra closed, in the middle of a turn.</p>
            <button
              type="button"
              class="btn primary"
              disabled={task.busy}
              onclick={() => void task.resumeInterrupted(session.project, session.id)}>Continue</button
            >
          </span>
        {/if}
        <span class="buttons">
          <label for="task-resume-field" class="visually-hidden">Resume with a message</label>
          <input id="task-resume-field" class="field" placeholder="Resume with a message" bind:value={task.reply} />
          <button type="submit" class="btn" class:primary={!box.interrupted} disabled={task.busy || !task.reply.trim()}
            >Resume</button
          >
        </span>
      </form>
    {:else if box.kind === "ended"}
      <p class="line" data-testid="task-ended">This task has ended.</p>
    {:else if box.kind === "research"}
      <div class="card" data-testid="task-report">
        <span class="buttons spread">
          <p class="line">{task.saved ? `Saved as ${task.saved}` : "Research changes no files."}</p>
          {#if task.saved}
            <button type="button" class="btn sm" onclick={() => task.saved && workspace.openFile(task.saved, "edit")}
              >Open</button
            >
          {:else}
            <button type="button" class="btn sm" disabled={task.busy} onclick={() => void task.saveReport()}
              >Save as doc</button
            >
          {/if}
        </span>
      </div>
    {:else if box.kind === "error"}
      <div class="card" data-testid="task-turn-failed">
        <span class="buttons spread">
          <p class="line">The last turn ended in an error.</p>
          {#if task.retryTurn}<button type="button" class="btn sm" onclick={task.retryTurn}>Retry</button>{/if}
        </span>
      </div>
    {/if}
  </div>
  {#if WITH_COMPOSER.has(box.kind)}
    <Composer bind:this={composer} {task} {session} {agent} {onlink} />
  {:else if task.error}
    <p class="error" role="alert">{task.error}</p>
  {/if}
</footer>

<style>
  .footer {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    width: min(100%, 720px);
    margin-inline: auto;
  }
  .box:empty {
    display: none;
  }
  .result {
    display: flex;
    align-items: center;
  }
  .card {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    margin: 0;
    padding: var(--sp-3);
    border: 1px solid var(--separator);
    border-radius: var(--r-lg);
    background: var(--s1);
  }
  .card.waits {
    border-color: var(--waits);
  }
  .ask,
  .line,
  .command {
    margin: 0;
  }
  .ask {
    overflow-wrap: anywhere;
  }
  .line {
    font: var(--t-small);
    color: var(--text-2);
  }
  .command {
    display: flex;
    align-items: center;
    gap: var(--btn-gap);
    font: var(--t-small);
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: var(--btn-gap);
  }
  .buttons.options {
    justify-content: flex-start;
  }
  .buttons.spread {
    justify-content: space-between;
  }
  .field {
    flex: 1;
    min-width: 0;
  }
  .error {
    margin: 0;
    font: var(--t-small);
    color: var(--danger);
  }
</style>
