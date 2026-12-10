<script lang="ts" module>
import { SvelteMap, SvelteSet } from "svelte/reactivity";

/**
 * Each card's own words and whether its field is open, by session and question: words typed on one card
 * stay there while another card is written in, and while the conversation redraws (owner, 2026-12-09).
 */
const typed = new SvelteMap<string, string>();
const wording = new SvelteSet<string>();
</script>

<script lang="ts">
// The questions a task's board holds for the person, as numbered cards at
// in its conversation where they were asked (docs/specs/readable-chat.md,
// "cards in place"): they scroll with it and stay there while new lines come
// under them, until they are answered, as the Coordinator's do (owner,
// 2026-12-09, variant A). Never pinned above the reply
// box, which stays free (owner, 2026-12-08). Each is answered in place: an
// option, Done, or the person's own words with files.
import { tick } from "svelte";
import ContextInput from "../agents/ContextInput.svelte";
import { ANSWER_IN_MESSAGE } from "../agents/context.svelte";
import { taskBoards } from "../board/boards.svelte";
import Choices from "../kit/Choices.svelte";
import PickSeveral from "../kit/PickSeveral.svelte";
import UndoLine from "../kit/UndoLine.svelte";
import type { SessionInfo } from "../lib/protocol";
import type { BoardEntry } from "../lib/protocol/board";
import { askLines, whyAndRest } from "../needs/ask";
import { onceTitle } from "../requests/changes";
import SettingsRequest from "../requests/SettingsRequest.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import type { OpenTask } from "./open-task.svelte";

let {
  task,
  session,
  entries,
  onlast,
}: {
  task: OpenTask;
  session: SessionInfo;
  /** The questions that wait for the person, the first one first. */
  entries: BoardEntry[];
  /** The last card was answered: the focus goes to the reply box, never the page (SR-2). */
  onlast?: () => void;
} = $props();

const { transport } = useOvra();
const boards = taskBoards(transport);

let list = $state<HTMLDivElement>();
/** This task's questions skipped a moment ago: each says so with Undo until it goes (round 13, 5A). */
const skipped = $derived(task.board ? boards.skipped(task.board) : []);

/** Skips `entry` at once; focus goes to the next card, else to its Undo, never the page. */
function skip(entry: BoardEntry): void {
  if (!task.board) return;
  boards.skip(task.board, entry.id);
  void tick().then(() => {
    const now = document.activeElement;
    if (now && now !== document.body && now.isConnected) return;
    (
      list?.querySelector<HTMLElement>(".ask-card") ?? list?.querySelector<HTMLElement>("[data-testid=task-ask-unskip]")
    )?.focus();
  });
}
/** Each card's answer field and its files (dropped, pasted or picked with @, as in the composer). */
const fields = $state<Record<string, HTMLTextAreaElement | undefined>>({});
const files = $state<Record<string, ContextInput | undefined>>({});
/** The question whose details are open. */
let opened = $state<string | null>(null);

const keyOf = (entry: BoardEntry) => `${session.id}:${entry.id}`;
const wordsOf = (entry: BoardEntry) => typed.get(keyOf(entry)) ?? "";

/** Which part asks, when a part does: the task's own agent goes unnamed. */
function askerName(entry: BoardEntry): string | null {
  return entry.author.kind === "worker" ? entry.author.name : null;
}

/** `words`: the person's own words, which may carry the field's files; a picked option or a press never does. */
async function reply(entry: BoardEntry, text: string, words = false): Promise<void> {
  const body = text.trim();
  if (!task.board || !body) return;
  // Taken now: the last card answered takes the cards away before the answer comes back.
  const cards = list;
  await task.run(async () => {
    // The board carries words only: an answer in words with files goes as the person's message, right
    // after the board's answer that points at it, so the lead's report counts it as this card's answer.
    const answerFiles = files[entry.id];
    const withFiles = words && (answerFiles?.hasFiles() ?? false);
    await boards.answer(task.board as string, entry.id, withFiles ? ANSWER_IN_MESSAGE : body);
    if (withFiles) await answerFiles?.sendWithFiles(session.id, body);
  });
  if (!task.error) {
    typed.delete(keyOf(entry));
    wording.delete(keyOf(entry));
    // No "Answered" line above the reply box: the answered card in the conversation says it (owner, 2026-12-08).
    // The answered card went: the focus goes to the next one that asks, else to the reply box (SR-2).
    void tick().then(() => {
      const now = document.activeElement;
      if (now && now !== document.body && now.isConnected) return;
      const next = cards?.isConnected ? cards.querySelector<HTMLElement>(".ask-card") : null;
      if (next) next.focus();
      else onlast?.();
    });
  }
}
</script>

{#if entries.length > 0 || skipped.length > 0}
  <!-- Each question the task's board holds for the person, numbered, answered in place (docs/specs/readable-chat.md, step 3). -->
  <div class="asks" role="list" bind:this={list} aria-label="Asks you" data-testid="task-question">
    {#each skipped as gone (gone.question)}
      <div role="listitem" class="skipped">
        <UndoLine
          text="Skipped “{askLines({ text: gone.text }).title}”."
          testid="task-ask-unskip"
          onundo={() => boards.undoSkip(gone.question)}
        />
      </div>
    {/each}
    {#each entries as entry, i (entry.id)}
      {@const body = entry.body.kind === "question" ? entry.body : null}
      <!-- A step Claude's check stopped says the step in plain words; the card's own lines say why. -->
      {@const once = body?.settings?.length === 1 && body.settings[0]?.key === "once" ? body.settings[0] : null}
      {@const lines = once ? { title: onceTitle(once), more: "" } : askLines(body ?? { text: "" })}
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
            {#if !wording.has(keyOf(entry))}
              <button
                type="button"
                class="btn quiet sm"
                data-testid="task-ask-words"
                data-need-reply
                onclick={() => {
                  wording.add(keyOf(entry));
                  void tick().then(() => fields[entry.id]?.focus());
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
              titled={!!once}
              more={other}
              onanswer={(text) => reply(entry, text)}
            />
          {/if}
          {#if body?.multiple && body.options?.length}
            <!-- Several may be picked: ticks and one Answer (owner, 2026-12-08). -->
            <PickSeveral
              options={body.options}
              recommended={body.recommended}
              reason={body.reason}
              label={lines.title}
              small
              disabled={task.busy}
              more={other}
              onanswer={(text) => void reply(entry, text)}
            />
          {:else if body?.options?.length && !body.settings?.length}
            <!-- The same compact list as the Coordinator's (owner, 2026-12-10, variant A): a press answers. -->
            {#if !wording.has(keyOf(entry))}
              <Choices
                options={body.options}
                consequences={body.consequences ?? []}
                recommended={body.recommended}
                label={lines.title}
                disabled={task.busy}
                onpick={(o) => void reply(entry, body.options?.[o] ?? "")}
                onother={() => {
                  wording.add(keyOf(entry));
                  void tick().then(() => fields[entry.id]?.focus());
                }}
              />
            {/if}
          {:else if !body?.settings?.length || body?.done}
          <!-- Right-aligned as on macOS: "Other" first, the main button rightmost. -->
          <span class="buttons options">
            {#if !body?.settings?.length}{@render other()}{/if}
            {#if body?.done}
              <!-- Something the person does (sign in, plug in a device): Done once it is. -->
              {#if body.fallback}
                <button type="button" class="btn sm wrap" disabled={task.busy} onclick={() => void reply(entry, body.fallback ?? "")}
                  >{body.fallback}</button
                >
              {/if}
              <button
                type="button"
                class="btn sm wrap primary"
                data-testid="task-ask-done"
                disabled={task.busy}
                onclick={() => void reply(entry, body.done ?? "")}><Icon name="check" small />{body.done}</button
              >
            {/if}
          </span>
          {/if}
          {#if wording.has(keyOf(entry))}
            <form
              class="buttons"
              onsubmit={(event) => {
                event.preventDefault();
                void reply(entry, wordsOf(entry), true);
              }}
            >
              <label for="task-answer-{entry.id}" class="visually-hidden">Answer {i + 1}</label>
              <textarea
                id="task-answer-{entry.id}"
                class="field"
                rows="1"
                placeholder="Answer in your words"
                autocorrect="off"
                bind:this={fields[entry.id]}
                bind:value={() => wordsOf(entry), (value) => typed.set(keyOf(entry), value)}
                oninput={() => files[entry.id]?.refresh()}
                onclick={() => files[entry.id]?.refresh()}
                onkeydown={(event) => {
                  if (files[entry.id]?.keydown(event)) return;
                  if (event.code === "Escape") {
                    const card = event.currentTarget.closest<HTMLElement>(".ask-card");
                    // Closed, not thrown away: "Other" opens it again with the words in it.
                    wording.delete(keyOf(entry));
                    // Back to "Other", never the page (SR-2).
                    void tick().then(() => card?.querySelector<HTMLElement>("[data-testid=task-ask-words]")?.focus());
                    return;
                  }
                  if (event.code === "Enter" && !event.shiftKey && !event.isComposing) {
                    event.preventDefault();
                    if (wordsOf(entry).trim()) void reply(entry, wordsOf(entry), true);
                  }
                }}
              ></textarea>
              <button type="submit" class="btn sm" disabled={task.busy || !wordsOf(entry).trim()}>Answer</button>
            </form>
            <ContextInput
              bind:this={files[entry.id]}
              field={fields[entry.id]}
              bind:value={() => wordsOf(entry), (value) => typed.set(keyOf(entry), value)}
              project={session.project}
              target="answer:{session.id}:{entry.id}"
              id="task-answer-{entry.id}-context"
            />
          {/if}
          <!-- A question that no longer matters goes with one press, with Undo (owner, 2026-12-08; round 13, 5A).
               Last for Tab, after the answers; drawn at the head's end. -->
          <button
            type="button"
            class="btn quiet sm skip"
            data-testid="task-ask-skip"
            title="The agent goes on without an answer"
            disabled={task.busy}
            onclick={() => skip(entry)}>Skip</button
          >
        </div>
      </div>
    {/each}
  </div>
{/if}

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
    padding: var(--sp-4) var(--sp-5);
    /* The same card as on the Coordinator page: a hairline edge, round corners (owner picked E, 2026-12-10). */
    border: 1px solid var(--separator);
    border-radius: var(--r-xl);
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
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: var(--sp-2);
  }
  .ask-main > :global(*) {
    grid-column: 1 / -1;
  }
  .ask-main > .ask-head {
    grid-column: 1;
    grid-row: 1;
  }
  .ask-main > .skip {
    grid-column: 2;
    grid-row: 1;
    align-self: start;
  }
  .skipped {
    color: var(--text-2);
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
  /* A question rises into place as an approval does (ApprovalBox). */
  @keyframes ask-in {
    from {
      opacity: 0;
      transform: translateY(9px);
    }
  }
  .ask {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: var(--btn-gap);
  }
  /* A capsule field, as the approval box's Deny note. */
  .field {
    box-sizing: border-box;
    flex: 1;
    min-width: 0;
    min-height: var(--ctl);
    /* Six lines at most: a long answer scrolls inside, the card never outgrows the window (owner, 2026-12-09). */
    max-height: calc(6lh + var(--ctl) - 1lh);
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
</style>
