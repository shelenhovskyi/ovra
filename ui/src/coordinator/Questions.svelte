<script module lang="ts">
import { SvelteMap, SvelteSet } from "svelte/reactivity";

/** Words typed by question key, kept while the window lives: a field typed in and left keeps them (ADHD-2). */
const keptWords = new SvelteMap<string, string>();
/** Questions whose own-words field is open. */
const wording = new SvelteSet<string>();
</script>

<script lang="ts">
// The open questions for the person, on the Coordinator page
// (docs/specs/deferred-questions.md), quiet as Claude's own (owner,
// 2026-12-10, variant A): per task a footnote line with its title, which
// opens the task's conversation where it asked; then each question in one
// short sentence, the rest under it in small type, and its options as one
// compact list. A press on an option answers at once (the answered line has
// Change); "Other answer" opens a field for the person's own words.
import { tick } from "svelte";
import { thisComputer } from "../access/here.svelte";
import AgentText from "../agents/AgentText.svelte";
import ContextInput from "../agents/ContextInput.svelte";
import { ANSWER_IN_MESSAGE, sendAnswerFiles } from "../agents/context.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { taskBoards } from "../board/boards.svelte";
import Choices from "../kit/Choices.svelte";
import PickSeveral from "../kit/PickSeveral.svelte";
import type { Word } from "../kit/status";
import type { SessionInfo } from "../lib/protocol";
import { askLines } from "../needs/ask";
import type { Need } from "../needs/queue";
import { requestTitle } from "../requests/changes";
import SettingsRequest from "../requests/SettingsRequest.svelte";
import { useOvra } from "../shell/context";
import TaskLine from "./TaskLine.svelte";
import { groups, type Row } from "./questions";

let {
  list,
  title,
  project,
  word = () => null,
  footed = new Set(),
  onopen = () => {},
  onsent = () => {},
}: {
  /** The Needs you list, already limited to the project. */
  list: readonly Need[];
  /** A task's name by its lead session. */
  title: (lead: string) => string;
  /** The project the questions are of: their files go into it. */
  project: string;
  /** A task's state now, for its footnote line's glyph. */
  word?: (lead: string) => Word | null;
  /** Tasks whose line already stands right above: no footnote of their own here. */
  footed?: ReadonlySet<string>;
  /** The footnote was pressed: open the task's conversation at `since` (ms), where it asked. */
  onopen?: (lead: string, since: number | null) => void;
  /** After an answer went out: the page moves the focus to what waits next. */
  onsent?: () => void;
} = $props();

const { transport } = useOvra();
const boards = taskBoards(transport);
const sessions = agentSessions(transport);
const computer = thisComputer(transport);

/** A settings request's card says what Apply changes, not the agent's reason. */
function rowText(row: Row, lead: string): string {
  const settings = row.choices.settings;
  const session = sessions.byId.get(lead);
  if (!settings?.length || !session) return row.text;
  return requestTitle(settings, { session, newTasks: null, here: computer.here });
}

const words = keptWords;
/** Questions whose long rest shows whole: past two lines it folds, with Show all. */
let whole = $state<string[]>([]);
/** Questions whose rest is cut at two lines. */
let cut = $state<string[]>([]);
let busy = $state(false);
let failed = $state(false);
const fields = $state<Record<string, HTMLTextAreaElement | undefined>>({});
const files = $state<Record<string, ContextInput | undefined>>({});

const drawn = $derived(groups(list));

/** Notes whether a question's rest runs past its two lines. */
function folds(node: HTMLElement, key: string) {
  const check = () => {
    const over = node.scrollHeight > node.clientHeight + 1;
    if (over !== cut.includes(key)) cut = over ? [...cut, key] : cut.filter((k) => k !== key);
  };
  check();
  const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(check);
  observer?.observe(node);
  return { destroy: () => observer?.disconnect() };
}

/** Opens the field for the person's own words, with the focus in it. */
function other(row: Row): void {
  wording.add(row.key);
  void tick().then(() => fields[row.key]?.focus());
}

/** Answers `row` with `text`; `own`: the person's own words, which carry the field's files. */
async function send(row: Row, lead: string, text: string, own = false): Promise<void> {
  const body = text.trim();
  if (busy || !body) return;
  busy = true;
  failed = false;
  try {
    // The board carries words only: an answer with files goes to the task's lead as the person's message, first.
    const withFiles = own ? await sendAnswerFiles(transport, `answer:${row.key}`, lead, body) : false;
    await boards.answer(row.task, row.entry.id, withFiles ? ANSWER_IN_MESSAGE : body);
    words.delete(row.key);
    wording.delete(row.key);
    onsent();
  } catch {
    failed = true;
  } finally {
    busy = false;
  }
}

/** Enter sends the words, Escape closes the field (the words stay for "Other answer"). */
function fieldKeys(event: KeyboardEvent, row: Row, lead: string, alone: boolean): void {
  if (files[row.key]?.keydown(event)) return;
  if (event.code === "Escape" && !alone) {
    event.preventDefault();
    wording.delete(row.key);
    return;
  }
  if (event.code === "Enter" && !event.shiftKey && !event.isComposing) {
    event.preventDefault();
    void send(row, lead, words.get(row.key) ?? "", true);
  }
}
</script>

{#if drawn.length > 0}
  <section class="questions" aria-label="Questions for you" data-testid="coordinator-questions">
    {#each drawn as group (group.lead)}
      <div class="group">
        {#if !footed.has(group.lead)}
          <!-- The task, as a footnote: it opens the conversation where the question was asked (owner, 2026-12-10). -->
          <TaskLine
            title={title(group.lead)}
            word={word(group.lead)}
            before="Asked in"
            hook={false}
            onclick={() => onopen(group.lead, group.rows[0]?.since ?? null)}
          />
        {/if}
        {#each group.rows as row (row.key)}
          {@const options = row.choices.options ?? []}
          {@const settings = row.choices.settings ?? []}
          {@const lines = settings.length ? { title: rowText(row, group.lead), more: "" } : askLines(row.choices.title ? { text: row.text, title: row.choices.title } : { text: row.text })}
          {@const alone = options.length === 0 && settings.length === 0}
          {#if row.why}
            {@const key = `why:${row.key}`}
            <!-- Why it asks, in the words of the report it came from: the card stands away from that report, so the
                 person reads what its ids and names are without opening the task (owner, 2026-12-11). -->
            <div class="why" class:whole={whole.includes(key)} use:folds={key} data-testid="coordinator-question-why">
              <AgentText text={row.why} />
            </div>
            {#if cut.includes(key) || whole.includes(key)}
              <button
                type="button"
                class="btn quiet sm all"
                onclick={() => (whole = whole.includes(key) ? whole.filter((k) => k !== key) : [...whole, key])}
                >{whole.includes(key) ? "Show less" : "Show all"}</button
              >
            {/if}
          {/if}
          <div class="ask" data-row data-need={row.key} data-testid="coordinator-question" tabindex="-1">
            <p class="q">{lines.title}</p>
            {#if lines.more}
              <p class="more" class:whole={whole.includes(row.key)} use:folds={row.key}>{lines.more}</p>
              {#if cut.includes(row.key) || whole.includes(row.key)}
                <button
                  type="button"
                  class="btn quiet sm all"
                  onclick={() => (whole = whole.includes(row.key) ? whole.filter((k) => k !== row.key) : [...whole, row.key])}
                  >{whole.includes(row.key) ? "Show less" : "Show all"}</button
                >
              {/if}
            {/if}
            {#if settings.length && sessions.byId.get(group.lead)}
              {@const asking = sessions.byId.get(group.lead) as SessionInfo}
              <!-- The card says the change; why the agent asks for it shows here, not only in a tooltip. -->
              {#if row.text.trim() && row.text !== lines.title && !settings.some((s) => s.key === "once")}<p class="more" data-testid="settings-why">{row.text}</p>{/if}
              <SettingsRequest
                changes={settings}
                agreement={row.choices.agreement}
                session={asking}
                {busy}
                titled
                onanswer={(text) => send(row, group.lead, text)}
              />
            {:else if row.choices.multiple && options.length > 0}
              <!-- Several may be picked: ticks, one Answer (owner, 2026-12-08). -->
              <PickSeveral
                {options}
                recommended={row.choices.recommended}
                label={lines.title}
                small
                disabled={busy}
                onanswer={(text) => void send(row, group.lead, text)}
              />
            {:else if options.length > 0 && !wording.has(row.key)}
              <Choices
                {options}
                consequences={row.choices.consequences ?? []}
                recommended={row.choices.recommended}
                label={lines.title}
                disabled={busy}
                onpick={(i) => void send(row, group.lead, options[i] ?? "")}
                onother={() => other(row)}
              />
            {/if}
            {#if alone || wording.has(row.key)}
              <label class="visually-hidden" for="answer-{row.key}">Answer in your words</label>
              <textarea
                id="answer-{row.key}"
                class="field"
                rows="1"
                placeholder="Answer in your words"
                autocorrect="off"
                disabled={busy}
                bind:this={fields[row.key]}
                bind:value={() => words.get(row.key) ?? "", (value) => words.set(row.key, value)}
                oninput={() => files[row.key]?.refresh()}
                onclick={() => files[row.key]?.refresh()}
                onkeydown={(event) => fieldKeys(event, row, group.lead, alone)}
              ></textarea>
              <ContextInput
                bind:this={files[row.key]}
                field={fields[row.key]}
                bind:value={() => words.get(row.key) ?? "", (value) => words.set(row.key, value)}
                {project}
                target="answer:{row.key}"
                id="answer-{row.key}-context"
              />
            {/if}
          </div>
        {/each}
      </div>
    {/each}
    {#if failed}<p class="failed" role="alert">Could not send the answer. Try again.</p>{/if}
  </section>
{/if}

<style>
  .questions {
    display: flex;
    flex-direction: column;
    gap: var(--sp-4);
  }
  .group {
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
  }
  .ask {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    max-width: 100%;
  }
  .q {
    margin: 0 !important;
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .more {
    margin: calc(-1 * var(--sp-1)) 0 0 !important;
    color: var(--text-2);
    font: var(--t-small) !important;
    overflow-wrap: anywhere;
  }
  /* The rest of a question reads in two lines; past them Show all opens it in place, never a tooltip. */
  .more:not(.whole) {
    display: -webkit-box;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }
  /* Why it asks reads as the agent's words do, quieter, three lines until Show all. */
  .why {
    color: var(--text-2);
    overflow-wrap: anywhere;
  }
  .why:not(.whole) {
    max-height: 3lh;
    overflow: hidden;
  }
  .all {
    align-self: flex-start;
    margin: calc(-1 * var(--sp-2)) 0 0 calc(-1 * var(--sp-2));
  }
  /* The answer in the person's words: the same field as a task's own answer (task/AskCards.svelte). */
  .field {
    box-sizing: border-box;
    display: block;
    width: 100%;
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
  .failed {
    margin: 0 !important;
    color: var(--text-2);
    font: var(--t-small);
  }
</style>
