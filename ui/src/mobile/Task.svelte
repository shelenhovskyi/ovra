<script lang="ts">
// A task, the way the desktop shows it: its status, any request inline with
// Allow and Deny, what it did (one line per run of steps), its summary when
// it is ready, its parts, a reply box and Stop. Starting tasks, Always
// allow, Keep and Discard stay on the computer (ADR 0014).
import { partTitle } from "../agents/part-title";
import { isBusy, isEnded } from "../agents/status";
import { sessionSummary } from "../agents/summary";
import TaskSummary from "../agents/TaskSummary.svelte";
import { describeTool, verbAndObject } from "../approvals/describe";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { isStill, statusKind, WORD, WORD_GLYPH } from "../kit/status";
import type { AgentMessage } from "../lib/protocol";
import Icon from "../shell/Icon.svelte";
import ApprovalCard from "./ApprovalCard.svelte";
import { renderPhoneChat } from "./chat";
import Header from "./Header.svelte";
import type { Phone } from "./phone.svelte";
import QuestionCard from "./QuestionCard.svelte";
import { href } from "./route";
import { files, phrase, taskOf } from "./tasks";

let { phone, session: id }: { phone: Phone; session: string } = $props();

/** Only the latest messages; the full log is on the computer. */
const SHOWN = 60;
/** A run of steps names this many, then counts the rest. */
const NAMED_STEPS = 2;

const session = $derived(phone.session(id));
const task = $derived(taskOf(phone, id));
const messages = $derived(phone.transcripts.get(id) ?? []);
const shown = $derived(messages.slice(-SHOWN));
const project = $derived(session ? phone.project(session.project)?.name : undefined);
const changed = $derived(task?.reviews.flatMap((r) => r.files) ?? []);
const summary = $derived(
  task?.word === "ready-for-review"
    ? sessionSummary(task.reviews.find((r) => r.session === id) ?? task.reviews[0], messages)
    : null,
);
const workers = $derived(task?.task?.coordinator === id ? task.task.workers : []);
let text = $state("");
let sending = $state(false);

$effect(() => {
  if (phone.status === "open" && !phone.transcripts.has(id)) void phone.loadTranscript(id);
});

type Step = { verb: string; object: string };
type Line =
  | { key: string; kind: "you" | "agent" | "error"; text: string }
  /** `open`: one of its steps has no result yet (it waits for Allow, or runs). */
  | { key: string; kind: "steps"; steps: Step[]; more: number; open: boolean };

/** What was said, with each run of steps on one line: "Run ls -la, Edit README.md, 3 more". */
function lines(list: AgentMessage[]): Line[] {
  const out: Line[] = [];
  let steps: Step[] = [];
  let open = false;
  const answered = new Set(list.flatMap((m) => (m.kind === "tool_result" ? [m.tool_use_id] : [])));
  // An ended session runs nothing: a call it never answered is not "still running".
  const live = session !== undefined && !isEnded(session.status);
  const flush = (key: string) => {
    if (steps.length === 0) return;
    out.push({
      key: `s${key}`,
      kind: "steps",
      steps: steps.slice(0, NAMED_STEPS),
      more: steps.length - NAMED_STEPS,
      open,
    });
    steps = [];
    open = false;
  };
  list.forEach((m, i) => {
    const key = String(messages.length - list.length + i);
    if (m.kind === "tool_use" && !m.parent) {
      steps.push(verbAndObject(describeTool(m.name, m.input, m.call)));
      if (live && !answered.has(m.id)) open = true;
    } else if (m.kind === "interrupted") steps.push({ verb: "Stopped by you", object: "" });
    else if (m.kind === "user_text") {
      flush(key);
      out.push({ key, kind: "you", text: m.text });
    } else if (m.kind === "assistant_text" && !m.parent) {
      flush(key);
      out.push({ key, kind: "agent", text: m.text });
    } else if (m.kind === "error") {
      flush(key);
      out.push({ key, kind: "error", text: m.message });
    }
  });
  flush("end");
  return out;
}

async function send(event: SubmitEvent): Promise<void> {
  event.preventDefault();
  const reply = text.trim();
  if (!reply || sending) return;
  sending = true;
  if (await phone.reply(id, reply)) text = "";
  sending = false;
}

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
    <button type="button" class="btn quiet sm" onclick={() => void phone.stop(id)}>Close</button>
  {/if}
{/snippet}

<Header title={session?.title ?? "Task"} status={phone.status} end={stop} />

{#if session && task}
  <p class="state" data-testid="agent-state">
    <StatusGlyph {...WORD_GLYPH[task.word]} />
    <span>{WORD[task.word]}{task.note && task.word !== "ready-for-review" ? ` · ${task.note}` : ""}</span>
    {#if project && phone.projects.length > 1}<span>· {project}</span>{/if}
  </p>

  {#each task.asking as request (request.id)}
    <ApprovalCard {phone} {request} who={who(request.session)} />
  {/each}

  {#if task.task}
    {@const board = task.task.id}
    {#each task.questions as entry (entry.id)}
      <QuestionCard {phone} task={board} {entry} />
    {/each}
  {/if}

  {#if task.word === "ready-for-review"}
    <section class="card" aria-labelledby="ready-title" data-testid="ready">
      <h2 id="ready-title">Ready for review</h2>
      {#if summary}
        <TaskSummary {summary} />
      {:else if task.reviews[0]?.summary}
        <p>{task.reviews[0].summary}</p>
      {/if}
      <p class="fine">+{changed.reduce((n, f) => n + f.additions, 0)} −{changed.reduce((n, f) => n + f.deletions, 0)} · {files(changed.length)}. Keep or discard on your computer.</p>
    </section>
  {/if}

  {#if workers.length > 0 || task.task?.failed?.length}
    <h2 class="group-title">Parts</h2>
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
  {/if}

  <ol class="log" aria-label="Conversation">
    {#if messages.length > SHOWN}<li class="steps">Earlier messages are on your computer.</li>{/if}
    {#each lines(shown) as line (line.key)}
      <li class={line.kind}>
        {#if line.kind === "agent"}
          <!-- renderPhoneChat keeps only safe tags and attributes, and no links. -->
          <div class="md">{@html renderPhoneChat(line.text)}</div>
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

  {#if !isEnded(session.status)}
    <form class="compose" onsubmit={send}>
      <textarea aria-label="Reply" placeholder="Reply…" rows="2" bind:value={text}></textarea>
      <button type="submit" class="btn primary" aria-disabled={sending || !text.trim()}>Send</button>
    </form>
  {/if}
{:else if phone.loaded}
  <p role="status">This task is not on your computer any more.</p>
{/if}

<style>
  .state {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    margin: 0 0 var(--sp-4);
    color: var(--text-2);
    min-width: 0;
  }
  .state span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .card {
    display: grid;
    gap: var(--sp-3);
    padding: var(--sp-4);
    background: var(--s2);
    border: 1px solid var(--separator);
    border-radius: var(--r-lg);
    margin-bottom: var(--sp-3);
  }
  .card h2 {
    font: var(--t-title3);
    margin: 0;
  }
  .card p {
    margin: 0;
  }
  :global([data-testid="approval"]) {
    margin-bottom: var(--sp-3);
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
    margin: var(--sp-5) 0;
    display: grid;
    gap: var(--sp-3);
  }
  .log li {
    overflow-wrap: anywhere;
  }
  .you {
    justify-self: end;
    max-width: 85%;
    background: var(--s3);
    padding: var(--sp-2) var(--sp-4);
    border-radius: var(--r-lg);
    white-space: pre-wrap;
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .steps {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    color: var(--text-2);
    font: var(--t-small);
  }
  .steps code {
    font-family: var(--mono);
  }
  .steps :global(.icon) {
    color: var(--text-3);
    flex: none;
  }
  .error {
    color: var(--danger);
  }
  .md :global(p) {
    margin: 0 0 var(--sp-2);
  }
  .md :global(pre) {
    white-space: pre-wrap;
    font: 400 13px / 18px var(--mono);
  }
  .compose {
    position: sticky;
    bottom: max(var(--sp-3), env(safe-area-inset-bottom));
    display: flex;
    align-items: flex-end;
    gap: var(--sp-2);
    padding: var(--sp-2);
    background: var(--s2);
    border: 1px solid var(--separator);
    border-radius: var(--r-xl);
  }
  .compose textarea {
    border: 0;
    background: transparent;
    resize: none;
    padding: var(--sp-2) var(--sp-3);
  }
  .compose textarea:focus {
    outline: none;
  }
  .compose:focus-within {
    border-color: var(--accent);
  }
</style>
