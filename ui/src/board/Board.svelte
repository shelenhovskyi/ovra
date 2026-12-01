<script lang="ts">
// A task's board: one line on who holds what, the questions waiting on the
// person with a box to answer each, every entry in the order it was written,
// and a box for the person's own note. Questions show here and in the task
// list's "Answer" chip only: no toast, no sound.
import type { EntryId, TaskId } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { useOvra } from "../shell/context";
import { taskBoards } from "./boards.svelte";
import {
  authorName,
  entryHead,
  entryText,
  entryTime,
  inactiveWorkers,
  summary,
  type WorkerChanges,
  whoChanges,
  whoText,
} from "./describe";

/**
 * `id` and `labelledby`: the tab panel's own id and its tab's. `changes`:
 * the files each worker of the task changed, for "Who changes what".
 */
let {
  task,
  id,
  labelledby,
  changes = [],
}: { task: TaskId; id?: string; labelledby?: string; changes?: WorkerChanges[] } = $props();

const { transport } = useOvra();
const boards = taskBoards(transport);

$effect(() => boards.watch(task));

const entries = $derived(boards.entries.get(task) ?? []);
const open = $derived(boards.openForPerson(task));
const who = $derived(whoChanges(entries, changes));
const inactive = $derived(inactiveWorkers(changes));
const overlaps = $derived(who.filter((row) => row.overlap).length);
const answers = $state<Record<EntryId, string>>({});
let note = $state("");
let busy = $state(false);
let error = $state<string | null>(null);

async function run(write: () => Promise<void>): Promise<boolean> {
  busy = true;
  error = null;
  try {
    await write();
    return true;
  } catch (e) {
    error = e instanceof CoreError ? e.message : String(e);
    return false;
  } finally {
    busy = false;
  }
}

async function answer(question: EntryId): Promise<void> {
  const text = answers[question]?.trim();
  if (!text) return;
  if (await run(() => boards.answer(task, question, text))) delete answers[question];
}

/** One tap answers with the option's own words. */
async function pick(question: EntryId, option: string): Promise<void> {
  if (await run(() => boards.answer(task, question, option))) delete answers[question];
}

async function post(): Promise<void> {
  const text = note.trim();
  if (!text) return;
  if (await run(() => boards.post(task, text))) note = "";
}

/** Enter sends, Shift+Enter starts a new line, as in the reply box. */
function onEnter(event: KeyboardEvent, send: () => void): void {
  if (event.code !== "Enter" && event.code !== "NumpadEnter") return;
  if (event.shiftKey || event.isComposing || event.keyCode === 229) return;
  event.preventDefault();
  send();
}
</script>

<section
  class="board"
  role={labelledby ? "tabpanel" : undefined}
  {id}
  aria-label={labelledby ? undefined : "Board"}
  aria-labelledby={labelledby}
  data-testid="task-board"
>
  <p class="summary" data-testid="board-summary">{summary(entries, open.length, overlaps, inactive)}</p>
  {#if who.length > 0}
    <!-- Open by itself while two workers meet on a file: that is what needs a look. -->
    <details class="who-changes" open={overlaps > 0} data-testid="board-who">
      <summary>Who changes what</summary>
      <ul>
        {#each who as row (row.path)}
          <li class:overlap={row.overlap} data-testid="board-who-row">
            <code>{row.path}</code>
            <span>{whoText(row)}{#if row.overlap}<strong>{" · Overlap"}</strong>{/if}</span>
          </li>
        {/each}
      </ul>
      {#if overlaps > 0}
        <p class="why">
          Only one worker's version of a shared file can be kept as it is. Ovra refuses file edits by other workers to
          a file a worker claimed; leave a note here to say who keeps which.
        </p>
      {/if}
    </details>
  {/if}
  {#each open as question (question.id)}
    <form
      class="ask"
      data-testid="board-question"
      onsubmit={(event) => {
        event.preventDefault();
        void answer(question.id);
      }}
    >
      <p><span class="who">{authorName(question.author)} asks you</span>{entryText(question)}</p>
      {#if question.body.kind === "question" && question.body.options?.length}
        {@const body = question.body}
        <div class="options" role="group" aria-label="Answers">
          {#each body.options ?? [] as option, i (i)}
            <button
              type="button"
              class={body.recommended === i ? "btn primary" : "btn"}
              disabled={busy}
              data-testid="board-option"
              onclick={() => void pick(question.id, option)}
              >{option}{body.recommended === i ? " (recommended)" : ""}</button
            >
          {/each}
        </div>
        {#if body.reason}<p class="why">{body.reason}</p>{/if}
      {/if}
      <label class="visually-hidden" for={`answer-${question.id}`}>Your answer</label>
      <textarea
        id={`answer-${question.id}`}
        rows="2"
        placeholder="Your answer"
        bind:value={answers[question.id]}
        onkeydown={(event) => onEnter(event, () => void answer(question.id))}
      ></textarea>
      <!-- With options to tap, typing an answer is the second way, not the main one. -->
      <button
        type="submit"
        class={question.body.kind === "question" && question.body.options?.length ? "btn" : "btn primary"}
        disabled={busy || !answers[question.id]?.trim()}>Answer</button
      >
    </form>
  {/each}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <ol class="entries" aria-label="Entries">
    {#each entries as entry (entry.id)}
      <li data-testid="board-entry" data-kind={entry.body.kind}>
        <span class="who"
          >{authorName(entry.author)} · {entryHead(entry, entries)}{#if entry.at_ms !== undefined}<time
              datetime={new Date(entry.at_ms).toISOString()}>{entryTime(entry, new Date())}</time
            >{/if}</span
        >
        <p>{entryText(entry)}</p>
      </li>
    {/each}
  </ol>
  <form
    class="note"
    onsubmit={(event) => {
      event.preventDefault();
      void post();
    }}
  >
    <label class="visually-hidden" for={`board-note-${task}`}>Note for the agents</label>
    <textarea
      id={`board-note-${task}`}
      rows="2"
      placeholder="Note for the agents"
      bind:value={note}
      onkeydown={(event) => onEnter(event, () => void post())}
    ></textarea>
    <button type="submit" class="btn quiet sm" disabled={busy || !note.trim()}>Post</button>
  </form>
</section>

<style>
  .board {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding: 0 var(--sp-4) var(--sp-2);
  }
  p {
    margin: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .summary,
  .who {
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .who {
    display: block;
  }
  time {
    margin-left: var(--sp-2);
    color: var(--text-3);
    font-variant-numeric: tabular-nums;
  }
  .ask {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--sp-2);
    padding: var(--sp-3);
    background: var(--s2);
    border-radius: var(--radius);
  }
  .options {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-2);
  }
  .why {
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .who-changes summary {
    font-size: var(--fs-ui);
    color: var(--text-2);
    cursor: pointer;
  }
  .who-changes ul {
    list-style: none;
    margin: var(--sp-2) 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    font-size: var(--fs-ui);
  }
  .who-changes li {
    display: flex;
    flex-wrap: wrap;
    gap: 0 var(--sp-2);
    overflow-wrap: anywhere;
  }
  .who-changes li span {
    color: var(--text-2);
  }
  .who-changes .overlap span {
    color: var(--warn);
  }
  .who-changes strong {
    font-weight: 500;
  }
  .entries {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  .note {
    display: flex;
    align-items: flex-end;
    gap: var(--sp-2);
  }
  textarea {
    width: 100%;
    box-sizing: border-box;
    font: inherit;
    color: var(--text);
    background: var(--s1);
    border: 1px solid var(--separator);
    border-radius: var(--radius-sm);
    padding: var(--sp-2) var(--sp-2);
    resize: vertical;
  }
  .error {
    font-size: var(--fs-ui);
    color: var(--danger);
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
