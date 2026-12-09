<script module lang="ts">
import { SvelteMap } from "svelte/reactivity";

/** Picks and words by question key, kept while the window lives: a row typed in and left keeps them (ADHD-2). */
const keptPicks = new SvelteMap<string, number>();
const keptWords = new SvelteMap<string, string>();
const keptTicks = new SvelteMap<string, number[]>();
</script>

<script lang="ts">
// The open questions for the person, on the Coordinator page
// (docs/specs/deferred-questions.md): grouped by task, one row each with the
// answer that will be sent, the options and a field for the person's own
// words only when a row is opened, one Send. Agents keep working while these
// wait; nothing is sent before Send.
import { tick } from "svelte";
import { thisComputer } from "../access/here.svelte";
import ContextInput from "../agents/ContextInput.svelte";
import { ANSWER_IN_MESSAGE, sendAnswerFiles } from "../agents/context.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { taskBoards } from "../board/boards.svelte";
import type { SessionInfo } from "../lib/protocol";
import type { Need } from "../needs/queue";
import { requestTitle } from "../requests/changes";
import SettingsRequest from "../requests/SettingsRequest.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { groups, picks, type Row, toSend } from "./questions";

let {
  list,
  title,
  project,
  onsent = () => {},
}: {
  /** The Needs you list, already limited to the project. */
  list: readonly Need[];
  /** A task's name by its lead session. */
  title: (lead: string) => string;
  /** The project the questions are of: their files go into it. */
  project: string;
  /** After answers went out: the page moves the focus to what waits next. */
  onsent?: () => void;
} = $props();

const { transport } = useOvra();
const boards = taskBoards(transport);
const sessions = agentSessions(transport);
const computer = thisComputer(transport);

/** A settings request's row says what Apply changes, not the agent's reason. */
function rowText(row: Row, lead: string): string {
  const settings = row.choices.settings;
  const session = sessions.byId.get(lead);
  if (!settings?.length || !session) return row.text;
  return requestTitle(settings, { session, newTasks: null, here: computer.here });
}

const picked = keptPicks;
const words = keptWords;
const ticked = keptTicks;
let open = $state<string | null>(null);
/** Rows whose long question shows whole: past four lines it folds, with Show all (owner, 2026-12-09). */
let whole = $state<string[]>([]);
/** Rows whose question is cut at four lines. */
let cut = $state<string[]>([]);

let busy = $state(false);
let failed = $state(false);
let block = $state<HTMLElement>();
/** The open row's own words, its field and its files (as in the composer: dropped, pasted or picked with @). */
let openWords = $state("");
let openField = $state<HTMLTextAreaElement>();
let openFiles = $state<ContextInput>();

$effect(() => {
  if (open !== null) words.set(open, openWords);
});

const drawn = $derived(groups(list, picked, words, ticked));
/** The person opened, closed, picked or typed: which row is open is theirs from then on. */
let steered = false;
// In the conversation a question reads as one: the first opens at once, with its options under it, and stays
// the first one as more questions come, until the person opens another.
$effect(() => {
  const row = drawn[0]?.rows[0];
  if (steered || !row || open === row.key) return;
  open = row.key;
  openWords = words.get(row.key) ?? "";
});

/** Notes whether a question's text runs past its four lines. */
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
const sending = $derived(toSend(drawn));

function toggle(row: Row): void {
  steered = true;
  open = open === row.key ? null : row.key;
  openWords = open === null ? "" : (words.get(row.key) ?? "");
  // A settings row's answer is Apply: the focus goes there, not to the field under it (SR-4).
  if (open !== null && row.choices.settings?.length)
    void tick().then(() => block?.querySelector<HTMLElement>('[data-testid="settings-apply"]')?.focus());
}

function pick(row: Row, option: number): void {
  steered = true;
  if (row.ticks) {
    // A question that takes several: a press ticks or unticks the option.
    const now = row.ticks.includes(option) ? row.ticks.filter((i) => i !== option) : [...row.ticks, option];
    ticked.set(row.key, now);
  } else picked.set(row.key, option);
  words.delete(row.key);
}

/** Sends the answers; `touched`: only rows the person picked an option on or typed in (Enter in a field, MOT-2). */
async function send(touched = false): Promise<void> {
  const out = touched
    ? sending.filter((a) => picked.has(a.key) || ticked.has(a.key) || words.get(a.key)?.trim())
    : sending;
  if (busy || out.length === 0) return;
  busy = true;
  failed = false;
  // Read before the first answer lands: an answered list may take this block away.
  const answers = out.map((answer) => ({
    ...answer,
    lead: drawn.find((g) => g.rows.some((r) => r.key === answer.key))?.lead,
  }));
  try {
    for (const answer of answers) {
      // The board carries words only: an answer with files goes to the task's lead as the person's message, first.
      // Only the person's own words carry the field's files: a picked option goes alone.
      const withFiles =
        answer.lead && words.get(answer.key)?.trim()
        ? await sendAnswerFiles(transport, `answer:${answer.key}`, answer.lead, answer.text)
        : false;
      await boards.answer(answer.task, answer.question, withFiles ? ANSWER_IN_MESSAGE : answer.text);
      words.delete(answer.key);
      picked.delete(answer.key);
      ticked.delete(answer.key);
    }
    open = null;
    openWords = "";
    onsent();
  } catch {
    failed = true;
  } finally {
    busy = false;
  }
}

/** Arrows move between rows, digits pick an option of the open row, Enter in a field and Mod+Enter send. */
function keydown(event: KeyboardEvent): void {
  const typing = event.target instanceof HTMLTextAreaElement;
  if (typing && openFiles?.keydown(event)) return;
  if (event.code === "Enter" && !event.isComposing && (event.metaKey || event.ctrlKey || typing)) {
    event.preventDefault();
    const mod = event.metaKey || event.ctrlKey;
    // Enter in an empty field sends nothing, never another row's preset answer.
    if (mod || (event.target as HTMLTextAreaElement).value.trim()) void send(!mod);
    return;
  }
  if (typing) return;
  if (event.code === "ArrowDown" || event.code === "ArrowUp") {
    const rows = [...(block?.querySelectorAll<HTMLElement>("[data-row]") ?? [])];
    const at = rows.findIndex((r) => r.contains(document.activeElement));
    const next = rows[at + (event.code === "ArrowDown" ? 1 : -1)];
    if (at < 0 || !next) return;
    event.preventDefault();
    next.focus();
    return;
  }
  const digit = /^Digit([1-4])$/.exec(event.code);
  if (!digit || open === null) return;
  const row = drawn.flatMap((g) => g.rows).find((r) => r.key === open);
  const option = Number(digit[1]) - 1;
  if (!row || option >= (row.choices.options?.length ?? 0)) return;
  event.preventDefault();
  pick(row, option);
}

/** The opened row's field takes the focus when only words answer it. */
function focusWhenAlone(node: HTMLTextAreaElement, alone: boolean): void {
  if (alone) node.focus();
}
</script>

{#if drawn.length > 0}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <section class="questions" aria-label="Questions for you" data-testid="coordinator-questions" bind:this={block} onkeydown={keydown}>
    {#each drawn as group (group.lead)}
      <p class="task">{title(group.lead)}</p>
      <ul class="box">
        {#each group.rows as row (row.key)}
          {@const options = row.choices.options ?? []}
          {@const typed = row.words.trim()}
          {@const sends = picks(row)}
          <li>
            <button
              type="button"
              class="row"
              data-row
              data-need={row.key}
              aria-expanded={open === row.key}
              onclick={() => toggle(row)}
            >
              <span class="q" class:whole={whole.includes(row.key)} use:folds={row.key}>{rowText(row, group.lead)}</span>
              <span class="a" class:still={!typed && sends === undefined}
                >{typed || (sends ?? (row.choices.settings?.length ? "Needs your OK" : "Reply"))}</span
              >
              <span class="chev" class:down={open === row.key}><Icon name="chevron-right" small /></span>
            </button>
            {#if cut.includes(row.key) || whole.includes(row.key)}
              <button
                type="button"
                class="btn quiet sm all"
                onclick={() => (whole = whole.includes(row.key) ? whole.filter((k) => k !== row.key) : [...whole, row.key])}
                >{whole.includes(row.key) ? "Show less" : "Show all"}</button
              >
            {/if}
            {#if open === row.key}
              <div class="more">
                {#if row.choices.settings?.length && sessions.byId.get(group.lead)}
                  {@const asking = sessions.byId.get(group.lead) as SessionInfo}
                  <!-- The row says the change; why the agent asks for it shows here, not only in a tooltip. -->
                  {#if row.text.trim() && row.text !== rowText(row, group.lead) && !row.choices.settings.some((s) => s.key === "once")}<p class="fine" data-testid="settings-why">{row.text}</p>{/if}
                  <SettingsRequest
                    changes={row.choices.settings}
                    agreement={row.choices.agreement}
                    session={asking}
                    {busy}
                    titled
                    onanswer={async (text) => {
                      await boards.answer(row.task, row.entry.id, text);
                      open = null;
                      onsent();
                    }}
                  />
                {/if}
                {#if options.length > 0}
                  <!-- Several may be picked: ticks, one Send (owner, 2026-12-08). -->
                  <div class="opts" role={row.ticks ? "group" : "radiogroup"} aria-label={row.text}>
                    {#each options as option, i (i)}
                      <button
                        type="button"
                        role={row.ticks ? "checkbox" : "radio"}
                        class="opt"
                        class:several={row.ticks}
                        aria-checked={!typed && (row.ticks ? row.ticks.includes(i) : row.answer === i)}
                        onclick={() => pick(row, i)}
                      >
                        <span class="dot"
                          >{#if row.ticks && !typed && row.ticks.includes(i)}<Icon name="check" small />{/if}</span
                        >
                        <span class="l">{option}{#if row.choices.recommended === i}<span class="c"> Suggested</span>{/if}</span>
                        {#if row.choices.consequences?.[i]}<span class="c">{row.choices.consequences[i]}</span>{/if}
                      </button>
                    {/each}
                  </div>
                {/if}
                <label class="visually-hidden" for="answer-{row.key}">Answer in your words</label>
                <textarea
                  id="answer-{row.key}"
                  class="field"
                  rows="1"
                  placeholder={options.length > 0 || row.choices.settings?.length ? "Or answer in your words" : "Answer in your words"}
                  autocorrect="off"
                  bind:this={openField}
                  bind:value={openWords}
                  use:focusWhenAlone={options.length === 0 && !row.choices.settings?.length}
                  oninput={() => {
                    steered = true;
                    openFiles?.refresh();
                  }}
                  onclick={() => openFiles?.refresh()}
                ></textarea>
                <ContextInput
                  bind:this={openFiles}
                  field={openField}
                  bind:value={openWords}
                  {project}
                  target="answer:{row.key}"
                  id="answer-{row.key}-context"
                />
                {#if row.choices.reason || row.choices.meanwhile}
                  <p class="fine">
                    {row.choices.reason ?? ""}{row.choices.reason && row.choices.meanwhile ? " " : ""}{row.choices.meanwhile
                      ? `Meanwhile: ${row.choices.meanwhile}`
                      : ""}
                  </p>
                {/if}
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/each}
    {#if sending.length > 0}
      <p class="send">
        <span>{failed ? "Could not send every answer. Try again." : ""}</span>
        <button type="button" class="btn primary" disabled={busy} onclick={() => void send()}
          >Send {sending.length} {sending.length === 1 ? "answer" : "answers"}</button
        >
      </p>
    {/if}
  </section>
{/if}

<style>
  /* The answer in the person's words: the same field as a task's own answer (task/Footer.svelte). */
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
  .questions {
    display: flex;
    flex-direction: column;
  }
  .task {
    margin: var(--sp-4) 0 var(--sp-2) !important;
    color: var(--text-2);
    font: var(--t-caption) !important;
  }
  .task:first-child {
    margin-top: 0 !important;
  }
  .box {
    margin: 0;
    padding: 0;
    overflow: hidden;
    list-style: none;
    background: var(--s2);
    border: 1px solid var(--separator);
    border-radius: var(--r-md);
  }
  .box > li + li {
    border-top: 1px solid var(--separator);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    width: 100%;
    min-height: var(--ctl-lg);
    padding: var(--sp-2) var(--sp-4);
    color: var(--text);
    font: var(--t-body);
    text-align: start;
    background: none;
    border: 0;
  }
  button.row:hover {
    background: var(--s3);
  }
  .q {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  /* A question reads in the conversation, up to four lines; past them Show all opens the rest in place,
     never a tooltip over the conversation (owner, 2026-12-09). */
  .q:not(.whole) {
    display: -webkit-box;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 4;
    line-clamp: 4;
  }
  .row {
    align-items: flex-start;
  }
  .all {
    margin: calc(-1 * var(--sp-2)) 0 var(--sp-1) var(--sp-2);
  }
  .a {
    flex: none;
    max-width: 45%;
    overflow: hidden;
    color: var(--text-2);
    font: var(--t-small);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .a.still {
    color: var(--accent);
  }
  /* Open, the row's own options and field show the answer: the preview would say it twice. */
  .row[aria-expanded="true"] .a {
    display: none;
  }
  .chev {
    display: inline-flex;
    flex: none;
    color: var(--text-2);
  }
  .chev.down {
    transform: rotate(90deg);
  }
  .more {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding: 0 var(--sp-4) var(--sp-3);
  }
  .opts {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  .opt {
    display: grid;
    grid-template-columns: 16px minmax(0, 1fr);
    gap: 0 var(--sp-3);
    align-items: center;
    padding: var(--sp-2) var(--sp-3);
    color: var(--text);
    text-align: start;
    background: var(--s1);
    border: 1px solid var(--separator);
    border-radius: var(--r-md);
  }
  .opt:hover {
    background: var(--s3);
  }
  .opt[aria-checked="true"] {
    border-color: var(--accent);
  }
  .dot {
    width: 14px;
    height: 14px;
    border: 1.5px solid var(--text-2);
    border-radius: 50%;
  }
  .opt[aria-checked="true"] .dot {
    border: 4.5px solid var(--accent);
  }
  /* Several may be picked: a square box, ticked as a checkbox is. */
  .opt.several .dot {
    display: grid;
    place-items: center;
    border-radius: var(--r-xs);
  }
  .opt.several[aria-checked="true"] .dot {
    border: 0;
    color: var(--accent-ink);
    background: var(--accent);
  }
  .l {
    min-width: 0;
    font: var(--t-small);
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .c {
    grid-column: 2;
    color: var(--text-2);
    font: var(--t-caption);
    font-weight: 400;
  }
  /* "Suggested" after an option's name: Svelte trims the space inside its span. */
  .l > .c {
    margin-left: 0.4em;
  }
  .fine {
    margin: 0 !important;
    color: var(--text-2);
    font: var(--t-caption) !important;
    font-weight: 400 !important;
  }
  /* Send stays in sight at the bottom of the conversation while its questions scroll (owner 2026-12-06),
     in the card's own colour, so rows scroll under one calm surface. */
  .send {
    position: sticky;
    bottom: 0;
    z-index: 3;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-3);
    margin: var(--sp-2) 0 0 !important;
    padding: var(--sp-2) 0 0;
    background: var(--tray-bg, var(--s1));
  }
  /* What takes the focus or is scrolled to stops above the Send row, never under it. */
  .row,
  .opt,
  .field {
    scroll-margin-bottom: calc(var(--ctl) + 3 * var(--sp-2));
  }
  .send span {
    flex: 1;
    min-width: 12rem;
    color: var(--text-2);
    font: var(--t-small);
  }
  :focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
</style>
