<script lang="ts">
// The task sheet's footer (docs/specs/redesign-board.md, T4b): the one box
// the task waits on (footer.ts), drawn here. After an answer the same place
// holds a result line that takes the focus and keeps the box's height, so
// nothing that can be pressed lands where a decision button was (ROUND-3
// rule 1). The composer stays under the boxes that still take a message.
import { tick } from "svelte";
import ContextInput from "../agents/ContextInput.svelte";
import { ANSWER_IN_MESSAGE } from "../agents/context.svelte";
import PlanBar from "../agents/PlanBar.svelte";
import { taskPrompt } from "../agents/report";
import { agentSessions } from "../agents/sessions.svelte";
import { claudeAccounts } from "../agents/setup/claude-accounts.svelte";
import { claudeSignIn, projectTerminal } from "../agents/setup/sign-in.svelte";
import WorkerSetup from "../agents/WorkerSetup.svelte";
import ApprovalBox from "../approvals/ApprovalBox.svelte";
import { runsIn } from "../approvals/runs-in";
import { taskBoards } from "../board/boards.svelte";
import { handOff } from "../home/hand-off.svelte";
import ResultLine from "../kit/ResultLine.svelte";
import { aheadText } from "../kit/time";
import type { SessionInfo } from "../lib/protocol";
import type { BoardEntry } from "../lib/protocol/board";
import { askLines, whyAndRest } from "../needs/ask";
import SettingsRequest from "../requests/SettingsRequest.svelte";
import DecisionBar from "../review/DecisionBar.svelte";
import type { OpenReview } from "../review/open-review.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { sidePick } from "../side/pick.svelte";
import Composer from "./Composer.svelte";
import { DECIDES, ENDED, type FooterKind, RESULT_MS, WITH_COMPOSER } from "./footer";
import type { OpenTask } from "./open-task.svelte";
import PartsAsk from "./PartsAsk.svelte";
import type { SheetFooter } from "./sheet-footer.svelte";

let {
  task,
  footer,
  session,
  agent,
  review = null,
  onlink,
  composed = $bindable(false),
}: {
  task: OpenTask;
  footer: SheetFooter;
  session: SessionInfo;
  agent: string;
  /** The task's review, for the decision bar. */
  review?: OpenReview | null;
  onlink?: (href: string) => void;
  /** The reply box shows, and with it the task's access under the field. */
  composed?: boolean;
} = $props();

const { transport, workspace } = useOvra();
const sessions = agentSessions(transport);
const boards = taskBoards(transport);
const accounts = claudeAccounts(transport);
// A signed-out account signs in with one press, and the task goes on by itself.
const signIn = claudeSignIn(transport);
/** Forgets this card's wait to go on: another task, or the card gone, ends it. */
let forgetSignIn: (() => void) | null = null;
$effect(() => {
  void session.id;
  void box.kind;
  return () => {
    forgetSignIn?.();
    forgetSignIn = null;
  };
});

let composer = $state<Composer>();
let answer = $state("");
/** The answer's field and its files (dropped, pasted or picked with @, as in the composer). */
let answerField = $state<HTMLTextAreaElement>();
let answerFiles = $state<ContextInput>();
/** The height of the last box whose buttons decided something: a result line keeps it. */
let decided = $state(0);
let boxEl = $state<HTMLDivElement>();
/** The kind on screen, measured before the next one replaces it. */
let drawn: FooterKind | null = null;

const box = $derived(footer.box);
/** The footer went (its task closed) before a decision landed: no line is left to show. */
let gone = false;
$effect(() => () => {
  gone = true;
});
function resultLine(text: string): void {
  // An Allow once or a Deny says nothing: the next box or the reply box takes the place at once, with the focus.
  if (gone) return;
  if (text) footer.answer(text);
  else void tick().then(land);
}
$effect.pre(() => {
  const kind = box.kind;
  if (boxEl && drawn !== null && drawn !== kind) {
    if (DECIDES.has(drawn)) decided = boxEl.offsetHeight;
    // The focus was in the box that goes: it lands in the next one, never on the page (plan 6.4).
    if (boxEl.contains(document.activeElement)) void tick().then(land);
  }
  drawn = kind;
});

/**
 * The composer stays under the boxes that still take a message, and under a
 * result's decision while it holds text: a message "Go back to here" put back
 * is never out of sight.
 */
const withComposer = $derived(
  // An ended task that cannot go on takes no message: no field whose Send never works.
  WITH_COMPOSER.has(box.kind) && (!ENDED.has(session.status.state) || session.resumable),
);
$effect.pre(() => {
  composed = withComposer;
});

// The result line holds the answered box's height for RESULT_MS, so nothing
// that takes a press lands where Allow was; then the composer takes its place.
const showsResult = $derived(box.kind === "result");
$effect(() => {
  if (!showsResult || decided === 0) return;
  const timer = setTimeout(() => {
    decided = 0;
  }, RESULT_MS);
  return () => clearTimeout(timer);
});

/** Where the focus goes when the box that held it is replaced: never a button that decides. */
function land(): void {
  const now = document.activeElement;
  if (!boxEl?.isConnected || (now && now !== document.body)) return;
  const waiting = boxEl.querySelector<HTMLElement>("[data-testid=approval-box], .result [tabindex='-1']");
  if (waiting) waiting.focus();
  else if (withComposer && composer) composer.focus();
  else boxEl.focus();
}

/** The part whose copy could not be prepared, with its setup. */
const failedSetup = $derived(
  [session.id, ...sessions.workers(session.id)]
    .map((id) => {
      const role = sessions.roles.get(id);
      return { id, setup: role?.kind === "worker" ? role.setup : null };
    })
    .find((part) => part.setup?.failed),
);

/** A part's name as its row in Parts says it. */
function partName(id: string): string {
  return sessions.partTitle(id) ?? sessions.byId.get(id)?.title ?? "An agent";
}

/** Turn into task: the Coordinator field opens with the findings quoted; the person says what to do. */
function toTask(): void {
  if (task.report) handOff({ text: taskPrompt(task.question, task.report), how: "coordinator" });
}

/** Starts this task again with a signed-in account, in place of this one. */
function again(account: string): void {
  const first = task.messages?.find((m) => m.kind === "user_text" && m.from === "person");
  const role = sessions.roles.get(session.id)?.kind;
  handOff({
    text: first?.kind === "user_text" ? first.text : session.title,
    how:
      role === "coordinator"
        ? "coordinator"
        : role === "worker"
          ? "solo"
          : session.mode === "research"
            ? "research"
            : "folder",
    agent: session.agent,
    account,
    model: session.model ?? null,
    replaces: session.id,
  });
}

export async function focus(): Promise<void> {
  // A message put back into the reply under a decision: the composer comes up first.
  await tick();
  composer?.focus();
}

/** The question whose details are open, and the one being answered in words. */
let opened = $state<string | null>(null);
let wording = $state<string | null>(null);

/** Which part asks, when a part does: the task's own agent goes unnamed. */
function askerName(entry: BoardEntry): string | null {
  return entry.author.kind === "worker" ? entry.author.name : null;
}

/** `words`: the person's own words, which may carry the field's files; a picked option or a press never does. */
async function reply(entry: BoardEntry, text: string, words = false): Promise<void> {
  const body = text.trim();
  if (!task.board || !body) return;
  let withFiles = false;
  await task.run(async () => {
    // The board carries words only: an answer in words with files goes as the person's message, first.
    withFiles = words && ((await answerFiles?.sendWithFiles(session.id, body)) ?? false);
    await boards.answer(task.board as string, entry.id, withFiles ? ANSWER_IN_MESSAGE : body);
  });
  if (!task.error) {
    answer = "";
    // A part's question says whose it was: the line stays under the lead's conversation, where the part is not.
    const to = entry.author.kind === "worker" ? ` ${entry.author.name}` : "";
    resultLine(withFiles ? `Answered${to}` : `Answered${to}: ${body}`);
    // The answered card went: the focus goes to the next one that asks, else where `land` puts it (SR-2).
    void tick().then(() => {
      const now = document.activeElement;
      if (now && now !== document.body && now.isConnected) return;
      const next = boxEl?.querySelector<HTMLElement>(".ask-card");
      if (next) next.focus();
      else land();
    });
  }
}
</script>

<div class="footer" data-testid="task-footer" data-box={box.kind}>
  <div class="box" tabindex="-1" bind:this={boxEl}>
    {#if box.kind === "result"}
      <div class="result" style:min-height={decided ? `${decided}px` : null}><ResultLine text={box.text} /></div>
    {:else if box.kind === "approval"}
      {@const asked = { kind: "tool" as const, request: box.request }}
      <ApprovalBox {asked} page runs={runsIn(box.request, sessions.byId.get(box.request.session)?.mode, workspace.project)} onanswer={(_, __, said) => resultLine(said)} />
    {:else if box.kind === "site"}
      <!-- The site the task's browser waits to open: asked here as in the Coordinator's list, with Allow and Deny. -->
      <ApprovalBox asked={{ kind: "site", ask: box.ask }} page onanswer={(_, __, said) => resultLine(said)} />
    {:else if box.kind === "question"}
      <!-- Each question the task's board holds for the person, numbered, answered in place (docs/specs/readable-chat.md, step 3). -->
      <div class="asks" role="list" aria-label="Asks you" data-testid="task-question">
        {#each box.entries as entry, i (entry.id)}
          {@const body = entry.body.kind === "question" ? entry.body : null}
          {@const lines = askLines(body ?? { text: "" })}
          {@const told = whyAndRest(lines.more)}
          <div
            class="ask-card"
            role="listitem"
            tabindex="-1"
            data-testid="task-ask"
            data-need={task.board ? `question:${task.board}:${entry.id}` : undefined}
          >
            <span class="num" aria-hidden="true">{i + 1}</span>
            <div class="ask-main">
              <div class="ask-head">
                <p class="ask"><span class="visually-hidden">{`${i + 1}. `}</span>{lines.title}</p>
                {#if askerName(entry)}<span class="asker">{askerName(entry)}</span>{/if}
                {#if told.rest}
                  <button
                    type="button"
                    class="icon-btn"
                    class:turned={opened === entry.id}
                    aria-label="Details"
                    aria-expanded={opened === entry.id}
                    title="Details"
                    onclick={() => (opened = opened === entry.id ? null : entry.id)}><Icon name="chevron" small /></button
                  >
                {/if}
              </div>
              <!-- Why it asks, always in sight: a card with only a title and buttons leaves the person guessing (owner, 2026-12-07). -->
              {#if told.why}<p class="ask-more" data-testid="task-ask-why">{told.why}</p>{/if}
              {#if told.rest && opened === entry.id}<p class="ask-more">{told.rest}</p>{/if}
              {#snippet other()}
                {#if wording !== entry.id}
                  <button
                    type="button"
                    class="btn quiet sm"
                    data-testid="task-ask-words"
                    data-need-reply
                    onclick={() => {
                      wording = entry.id;
                      answer = "";
                      void tick().then(() => answerField?.focus());
                    }}><Icon name="reply" small />{body?.options?.length || body?.done || body?.settings?.length ? "Other" : "Answer"}</button
                  >
                {/if}
              {/snippet}
              {#if body?.settings?.length}
                <SettingsRequest
                  changes={body.settings}
                  agreement={body.agreement}
                  {session}
                  busy={task.busy}
                  more={other}
                  onanswer={(text) => reply(entry, text)}
                />
              {/if}
              {#if !body?.settings?.length || body?.options?.length || body?.done}
              <!-- Right-aligned as on macOS: "Other" first, the main button rightmost. -->
              <span class="buttons options">
                {#if !body?.settings?.length}{@render other()}{/if}
                {#each body?.options ?? [] as option, o (o)}
                  <button
                    type="button"
                    class="btn sm"
                    class:primary={body?.recommended === o}
                    title={body?.recommended === o ? body.reason : undefined}
                    disabled={task.busy}
                    onclick={() => void reply(entry, option)}
                    >{option}{#if body?.recommended === o}<span class="visually-hidden">, suggested</span>{/if}</button
                  >
                {/each}
                {#if body?.done}
                  <!-- Something the person does (sign in, plug in a device): Done once it is. -->
                  {#if body.fallback}
                    <button type="button" class="btn sm" disabled={task.busy} onclick={() => void reply(entry, body.fallback ?? "")}
                      >{body.fallback}</button
                    >
                  {/if}
                  <button
                    type="button"
                    class="btn sm primary"
                    data-testid="task-ask-done"
                    disabled={task.busy}
                    onclick={() => void reply(entry, body.done ?? "")}><Icon name="check" small />{body.done}</button
                  >
                {/if}
              </span>
              {/if}
              {#if wording === entry.id}
                <form
                  class="buttons"
                  onsubmit={(event) => {
                    event.preventDefault();
                    void reply(entry, answer, true);
                  }}
                >
                  <label for="task-answer" class="visually-hidden">Answer {i + 1}</label>
                  <textarea
                    id="task-answer"
                    class="field"
                    rows="1"
                    placeholder="Answer in your words"
                    bind:this={answerField}
                    bind:value={answer}
                    oninput={() => answerFiles?.refresh()}
                    onclick={() => answerFiles?.refresh()}
                    onkeydown={(event) => {
                      if (answerFiles?.keydown(event)) return;
                      if (event.code === "Escape") {
                        const card = event.currentTarget.closest<HTMLElement>(".ask-card");
                        wording = null;
                        // Back to "Other", never the page (SR-2).
                        void tick().then(() => card?.querySelector<HTMLElement>("[data-testid=task-ask-words]")?.focus());
                        return;
                      }
                      if (event.code === "Enter" && !event.shiftKey && !event.isComposing) {
                        event.preventDefault();
                        if (answer.trim()) void reply(entry, answer, true);
                      }
                    }}
                  ></textarea>
                  <button type="submit" class="btn sm" disabled={task.busy || !answer.trim()}>Answer</button>
                </form>
                <ContextInput
                  bind:this={answerFiles}
                  field={answerField}
                  bind:value={answer}
                  project={session.project}
                  target="answer:{session.id}"
                  id="task-answer-context"
                />
              {/if}
            </div>
          </div>
        {/each}
      </div>
    {:else if box.kind === "parts-ask"}
      <PartsAsk
        parts={box.parts}
        name={partName}
        onopen={(part) => {
          sidePick.part = part;
          workspace.setSide({ open: true, tab: "parts", scope: "task" });
        }}
        onanswer={resultLine}
      />
    {:else if box.kind === "signed-out"}
      <div class="card" role="alert" data-testid="task-signed-out">
        <p class="ask">{accounts.name(session.account)} account signed out</p>
        <span class="buttons">
          {#if task.fallback}
            {@const use = task.fallback.account}
            <button type="button" class="btn primary" disabled={task.busy} onclick={() => {
                forgetSignIn?.();
                again(use.id);
              }}>Use {use.name}</button
            >
          {/if}
          <button
            type="button"
            class="btn"
            class:primary={!task.fallback}
            title={signIn.command(session.account) ?? undefined}
            aria-disabled={signIn.account !== null}
            onclick={() => {
              // The send is taken at the press, so a wait never sends another task's request.
              const goOn = task.askAgain;
              // One wait per card: a second press replaces this card's own, never adds one.
              forgetSignIn?.();
              forgetSignIn = signIn.start(session.account, projectTerminal(workspace) ?? (() => {}), () => goOn?.());
            }}>{signIn.waiting(session.account) ? "Waiting for sign-in…" : "Sign in"}</button
          >
        </span>
        {#if signIn.error(session.account)}<p class="line" role="alert">{signIn.error(session.account)}</p>{/if}
      </div>
    {:else if box.kind === "setup-failed" && failedSetup}
      <WorkerSetup session={failedSetup.id} setup={failedSetup.setup} />
    {:else if box.kind === "decision" && review}
      <DecisionBar {review} {sessions} ondecided={resultLine} />
    {:else if box.kind === "parts-review" && review?.split}
      <!-- One bar for every part (docs/specs/keep-all-parts.md); Ask for changes writes to the Coordinator below. -->
      <DecisionBar
        {review}
        {sessions}
        onask={() => composer?.focus()}
        ondecided={resultLine}
      />
    {:else if box.kind === "parts-review"}
      {@const first = box.reviews[0]?.session ?? ""}
      {@const name = partName(first)}
      <div class="card" data-testid="task-parts-review">
        <span class="buttons spread">
          <p class="line">
            {box.reviews.length === 1 ? `${name} waits for review.` : `${box.reviews.length} agents wait for review.`}
          </p>
          <button
            type="button"
            class="btn primary sm"
            onclick={() => workspace.openSheet({ kind: "task", session: session.id, tab: "review", part: first })}
            >Review {name}</button
          >
        </span>
      </div>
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
          <button type="button" class="btn sm" data-testid="report-task" onclick={toTask}>Turn into task</button>
        </span>
      </div>
    {:else if box.kind === "plan-wait"}
      <div class="card" data-testid="task-plan-wait">
        <span class="buttons spread">
          <p class="line">
            {#if box.retry}
              The service was busy, so the last turn stopped. Ovra tries again at {aheadText(box.until, Date.now())}.
            {:else}
              Your plan reached its usage limit. The task goes on by itself at {aheadText(box.until, Date.now())}.
            {/if}
          </p>
          <button type="button" class="btn sm" disabled={task.busy} onclick={() => void task.cancelPlanWait()}
            >Don't continue</button
          >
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
  {#if withComposer}
    <Composer bind:this={composer} {task} {session} {agent} {onlink} />
  {:else if task.error}
    <p class="error" role="alert">{task.error}</p>
  {/if}
</div>

<style>
  .asks {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  /* A question as a quiet raised card, its number first: never a warm frame. */
  .ask-card {
    animation: ask-in var(--dur-3) var(--ease-out);
    display: grid;
    grid-template-columns: auto 1fr;
    gap: var(--sp-3);
    padding: var(--sp-3);
    border: 1px solid var(--separator);
    border-radius: var(--r-md);
    background: var(--s1);
  }
  .num {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: var(--warn-soft);
    color: var(--waits);
    font-size: 12px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .ask-main {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  .ask-head {
    display: flex;
    align-items: flex-start;
    gap: var(--sp-2);
  }
  .ask-head .ask {
    flex: 1;
    font-weight: 500;
    min-width: 0;
    line-height: 22px;
  }
  .asker {
    flex: none;
    color: var(--text-2);
    font-size: var(--fs-ui-sm);
    line-height: 22px;
  }
  .ask-more {
    margin: 0;
    color: var(--text-2);
    font-size: var(--fs-ui-sm);
  }
  .icon-btn {
    all: unset;
    display: grid;
    place-items: center;
    flex: none;
    width: 22px;
    height: 22px;
    border-radius: var(--r-xs);
    color: var(--text-2);
    cursor: pointer;
  }
  .icon-btn:hover {
    background: var(--btn);
    color: var(--text);
  }
  .icon-btn:focus-visible {
    outline: 2px solid var(--accent);
  }
  .icon-btn.turned {
    transform: rotate(180deg);
  }
  .footer {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    width: min(100%, var(--read-w));
    margin-inline: auto;
  }
  /* The decision bar spans the sheet (concept B): Discard on the left, Keep on the right. */
  .footer[data-box="decision"] {
    width: 100%;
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
  /* A question rises into place as an approval does (ApprovalBox). */
  @keyframes ask-in {
    from {
      opacity: 0;
      transform: translateY(9px);
    }
  }
  .ask,
  .line {
    margin: 0;
  }
  .ask {
    overflow-wrap: anywhere;
  }
  .line {
    font: var(--t-small);
    color: var(--text-2);
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: var(--btn-gap);
  }
  .buttons.spread {
    justify-content: space-between;
  }
  /* A capsule field, as the approval box's Deny note. */
  .field {
    box-sizing: border-box;
    flex: 1;
    min-width: 0;
    min-height: var(--ctl);
    max-height: 30vh;
    /* One line until the answer wraps: then the field grows with it. */
    field-sizing: content;
    resize: none;
    padding: calc((var(--ctl) - 1lh) / 2 - 1px) var(--sp-4);
    color: var(--text);
    font: var(--t-body);
    background: var(--s0);
    border: 1px solid var(--separator);
    border-radius: var(--r-control);
  }
  .error {
    margin: 0;
    font: var(--t-small);
    color: var(--danger);
  }
</style>
