<script lang="ts">
// The rows of the open Needs you list (docs/specs/redesign-board.md, N3), in
// walk order: one per task (ADR 0022, amended 2026-12-04), which opens its
// conversation, where the details are. A task's approvals are answered right
// here (owner, 2026-12-04): one approval sits in its task's line with Deny and
// Allow; several get a line each under the task's name, with what each asks.
// A question with choices is answered here too (owner, 2026-12-07): its
// options or Done under what it asks, and Reply, which opens the task's own
// answer field. Anything else of the task (a question with settings, a result)
// is counted in its line. An answered request leaves the list at once: the
// count drops with it. Work to look at (owner, 2026-12-08) comes first, under
// "To look at": a task whose changes wait for Keep, and one Ovra kept on its
// own that the person has not seen, each with Look, then "Look at all N".

import { tick } from "svelte";
import { SvelteSet } from "svelte/reactivity";
import { ARM_MS, approvalQueue } from "../approvals/queue.svelte";
import { taskBoards } from "../board/boards.svelte";
import { sessionBrowsers } from "../browser/browser.svelte";
import { announce } from "../kit/announce.svelte";
import Cut from "../kit/Cut.svelte";
import PickSeveral from "../kit/PickSeveral.svelte";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD, WORD_GLYPH, type Word } from "../kit/status";
import UndoLine from "../kit/UndoLine.svelte";
import type { BoardEntry, PermissionRequest, Project, SessionId } from "../lib/protocol";
import type { LookEntry } from "../review/look-list";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import ProjectMark from "../shell/ProjectMark.svelte";
import { askLines } from "./ask";
import { type Need, perTask, type Row } from "./queue";
import { askLine, manyLine, rowText, waited } from "./rows";

let {
  rows,
  now,
  title,
  openTask = null,
  mark = () => null,
  away = () => "",
  project = () => null,
  proposed = [],
  onopen,
  onreply = () => {},
  onproposed = () => {},
  look = [],
  onlook = () => {},
  onlookall = () => {},
}: {
  rows: Row[];
  /** The clock "waiting 12 min" is read against. */
  now: number;
  /** A task's name by the session its sheet opens on. */
  title: (lead: SessionId) => string;
  /** The task whose sheet is open: its approval is answered there, not twice. */
  openTask?: SessionId | null;
  /** How the session's agent runs when that is a risk ("No sandbox"), beside its approvals. */
  mark?: (session: SessionId) => string | null;
  /** Where a request runs when that is not its usual place (`runsAway`), said in its row. */
  away?: (request: PermissionRequest) => string;
  /** The project a row belongs to, marked while several are open (docs/specs/several-projects.md). */
  project?: (need: Need) => Project | null;
  onopen: (need: Need) => void;
  /** Reply to a question in words: its task opens with the answer's field ready. */
  onreply?: (need: Need) => void;
  /** Tasks a Coordinator proposed that wait for Start (Checks with you), first: each opens its Coordinator. */
  proposed?: { project: Project; text: string }[];
  onproposed?: (project: Project) => void;
  /** The work to look at (`review/look-list.ts`): its tasks leave the rows below unless something else of them waits. */
  look?: LookEntry[];
  onlook?: (lead: SessionId) => void;
  onlookall?: () => void;
} = $props();

const { transport } = useOvra();
const queue = approvalQueue(transport);
const browsers = sessionBrowsers(transport);
const boards = taskBoards(transport);

const looked = $derived(new Set(look.map((e) => e.lead)));
/** Every task that waits, but one whose only wait is its work to look at: that one is under To look at. */
const shown = $derived(
  perTask(rows).filter(
    ({ row, more }) => !(looked.has(row.need.lead) && [row.need, ...more].every((n) => n.kind === "review")),
  ),
);

// Deny and Allow take a press only a moment after the list opened, so a
// double click on Needs you never answers (as the approval box does).
let armed = $state(false);
$effect(() => {
  const wait = setTimeout(() => (armed = true), ARM_MS);
  return () => clearTimeout(wait);
});
let failed = $state<string | null>(null);

/**
 * Where focus goes once an answered row leaves the list: the row now in its place, else the one above, else the list's
 * first button, never the page (round 13, KEY-3). Call before the answer goes; await what it returns after.
 */
function holdFocus(): () => Promise<void> {
  const from = document.activeElement;
  const row = from instanceof HTMLElement ? from.closest("li.task") : null;
  const list = row?.parentElement;
  const box = list?.parentElement;
  const at = list ? [...list.children].indexOf(row as Element) : -1;
  return async () => {
    await tick();
    requestAnimationFrame(() => {
      const now = document.activeElement;
      if (!box || (now && now !== document.body && now.isConnected)) return;
      const rows = [...(list?.isConnected ? list.children : [])];
      const next = rows[Math.min(at, rows.length - 1)] ?? box;
      next.querySelector<HTMLElement>("button:not([disabled])")?.focus();
    });
  };
}

async function answer(need: Need, allow: boolean): Promise<void> {
  if (!armed) return;
  failed = null;
  const back = holdFocus();
  if (need.what === "tool") {
    if (!(await queue.answer(need.request.id, allow ? "allow" : "deny"))) failed = queue.error;
  } else if (need.what === "site") {
    try {
      await browsers.answer(need.ask, allow);
    } catch (err) {
      failed = `Could not send the answer: ${err instanceof Error ? err.message : String(err)}`;
    }
  }
  await back();
}

type Question = Extract<BoardEntry["body"], { kind: "question" }>;

/** A question the menu answers itself: one with options or a Done, and no settings to look over. */
function choices(need: Need): Question | null {
  if (need.what !== "question" || need.task === null) return null;
  const body = need.entry.body;
  if (body.kind !== "question" || body.settings?.length) return null;
  return body.options?.length || body.done ? body : null;
}

/** Questions whose answer is on its way: a second press sends no second answer. */
const sending = new SvelteSet<string>();

async function pick(need: Need, text: string): Promise<void> {
  if (!armed || sending.has(need.key) || need.what !== "question" || need.task === null) return;
  failed = null;
  sending.add(need.key);
  const back = holdFocus();
  try {
    await boards.answer(need.task, need.entry.id, text);
    announce(`Answered: ${text}`);
  } catch (err) {
    failed = `Could not send the answer: ${err instanceof Error ? err.message : String(err)}`;
  } finally {
    sending.delete(need.key);
  }
  await back();
}

/** Skips a question at once, with Undo at the list's top until it goes (round 13, 5A). */
function skip(need: Need): void {
  if (!armed || need.what !== "question" || need.task === null) return;
  const back = holdFocus();
  boards.skip(need.task, need.entry.id);
  void back();
}
const skipped = $derived(boards.skipped());

/** What the menu answers itself: a request with Deny and Allow, or a question with choices; not while its task's sheet is open. */
function answerable(need: Need): boolean {
  return need.what === "tool" || need.what === "site" || choices(need) !== null;
}

/** The id of a request's line, which its Deny and Allow are described by. */
function idOf(need: Need): string {
  return `need-${need.key.replace(/[^\w-]/g, "_")}`;
}

function name(need: Need): string {
  return need.session === need.lead ? title(need.lead) : `${title(need.lead)} · ${title(need.session)}`;
}
</script>

{#snippet answers(need: Need, about: string)}
  <span class="answers">
    <button
      type="button"
      class="btn sm"
      aria-disabled={!armed}
      aria-describedby={about}
      onclick={() => void answer(need, false)}>Deny</button
    >
    <button
      type="button"
      class="btn sm primary"
      aria-disabled={!armed}
      aria-describedby={about}
      onclick={() => void answer(need, true)}>Allow</button
    >
  </span>
{/snippet}

<!-- Under what it asks, from its first letter, so a long option wraps under the others: Reply in words last. -->
{#snippet picks(need: Need, body: Question, about: string)}
  {#snippet replyButton()}
    <button
      type="button"
      class="btn quiet sm"
      aria-describedby={about}
      title="The agent goes on without an answer"
      onclick={() => skip(need)}>Skip</button
    >
    <button type="button" class="btn quiet sm" aria-describedby={about} onclick={() => onreply(need)}
      ><Icon name="reply" small />Reply</button
    >
  {/snippet}
  {#if body.multiple && body.options?.length}
    <!-- Several may be picked: ticks and one Answer (owner, 2026-12-08). -->
    <PickSeveral
      options={body.options}
      recommended={body.recommended}
      reason={body.reason}
      label={body.text}
      small
      disabled={!armed || sending.has(need.key)}
      more={replyButton}
      onanswer={(text) => void pick(need, text)}
    />
  {:else}
  <span class="answers picks" data-testid="needs-picks">
    {#each body.options ?? [] as option, o (o)}
      <button
        type="button"
        class="btn sm wrap"
        class:primary={body.recommended === o}
        title={body.recommended === o ? body.reason : undefined}
        aria-disabled={!armed || sending.has(need.key)}
        aria-describedby={about}
        onclick={() => void pick(need, option)}
        >{option}{#if body.recommended === o}<span class="visually-hidden">, suggested</span>{/if}</button
      >
    {/each}
    {#if body.done}
      {#if body.fallback}
        <button type="button" class="btn sm wrap" aria-disabled={!armed || sending.has(need.key)} aria-describedby={about} onclick={() => void pick(need, body.fallback ?? "")}
          >{body.fallback}</button
        >
      {/if}
      <button type="button" class="btn sm wrap primary" aria-disabled={!armed || sending.has(need.key)} aria-describedby={about} onclick={() => void pick(need, body.done ?? "")}
        ><Icon name="check" small />{body.done}</button
      >
    {/if}
    {@render replyButton()}
  </span>
  {/if}
{/snippet}

{#snippet badge(need: Need, word: Word)}
  <!-- One mark leads a row: the project's while several are open, else the state's glyph. -->
  {@const of = project(need)}
  <span class="lead">{#if of}<ProjectMark project={of} small /><span class="visually-hidden">{of.name}:</span>{:else}<StatusGlyph
      kind={WORD_GLYPH[word].kind}
      still={WORD_GLYPH[word].still}
    />{/if}</span
  >
{/snippet}

{#each skipped as gone (gone.question)}
  <div class="skipped">
    <UndoLine text="Skipped “{askLines({ text: gone.text }).title}”." testid="needs-unskip" onundo={() => boards.undoSkip(gone.question)} />
  </div>
{/each}
{#if shown.length === 0 && proposed.length === 0 && look.length === 0}
  {#if skipped.length === 0}<p class="empty">Nothing is waiting for you.</p>{/if}
{:else}
  {#if failed}<p class="failed" role="alert">{failed}</p>{/if}
  {#if look.length > 0}
    <h3 class="group" id="needs-look">To look at</h3>
    <ul class="rows" aria-labelledby="needs-look" data-testid="needs-look">
      {#each look as entry (entry.lead)}
        <li class="task" data-testid="needs-look-row">
          <div class="row">
            <button type="button" class="open" onclick={() => onlook(entry.lead)}>
              <span class="lead"><StatusGlyph kind={entry.kind === "waits" ? "ready" : "done"} /></span>
              <span class="what two"
                ><span class="top"><span class="name"><Cut text={title(entry.lead)} /></span></span>{" "}<span class="sub"
                  ><span class="line">{entry.kind === "waits" ? "Waits for you" : "Kept on its own"}</span></span
                ></span
              >
            </button>
            <span class="answers"
              ><button
                type="button"
                class="btn sm"
                class:primary={entry.kind === "waits"}
                aria-label="Look at {title(entry.lead)}"
                onclick={() => onlook(entry.lead)}>Look</button
              ></span
            >
          </div>
        </li>
      {/each}
    </ul>
    {#if look.length > 1}
      <div class="all"><button type="button" class="btn quiet sm" onclick={onlookall}>Look at all {look.length}</button></div>
    {/if}
    {#if shown.length > 0 || proposed.length > 0}<div class="split" aria-hidden="true"></div>{/if}
  {/if}
  <ul class="rows">
    {#each proposed as each, i (i)}
      <li class="task" data-testid="needs-proposal">
        <div class="row">
          <button type="button" class="open" onclick={() => onproposed(each.project)}>
            <span class="lead"><StatusGlyph kind="needs-you" /></span>
            <span class="what two"
              ><span class="top"><span class="name"><Cut text={each.text || "A new task"} /></span></span>{" "}<span class="sub"
                ><span class="word">Waits to start</span></span
              ></span
            >
          </button>
        </div>
      </li>
    {/each}
    {#each shown as { row, more } (row.need.key)}
      {@const need = row.need}
      {@const all = [need, ...more]}
      {@const asked = openTask === need.lead ? [] : all.filter(answerable)}
      {@const rest = all.filter((n) => !asked.includes(n))}
      {@const single = all.length === 1 && asked.length === 1}
      {@const text = rowText(need)}
      {@const since = waited(need.since, now)}
      <li class="task" data-testid="needs-row" data-asks={asked.length > 0 || undefined}>
        {#if single}
          {@const ask = askLine(need)}
          {@const about = idOf(need)}
          <div class="row">
            <button
              type="button"
              class="open"
              title={ask.whole || undefined}
              onclick={() => onopen(need)}
            >
              {@render badge(need, text.word)}
              <span class="what two" id={about}
                ><span class="top"
                  ><span class="name"><Cut text={name(need)} /></span>{@render marks(need)}{#if since}<span class="since"
                      >{since}</span
                    >{/if}</span
                >{" "}<span class="line ask"><Cut text={ask.line} /></span></span
              >
            </button>
            {#if !choices(need)}{@render answers(need, about)}{/if}
          </div>
          {@const body = choices(need)}
          {#if body}{@render picks(need, body, about)}{/if}
        {:else}
          <div class="row">
            <button
              type="button"
              class="open"
              aria-current={openTask === need.lead ? "true" : undefined}
              onclick={() => onopen(need)}
            >
              {@render badge(need, text.word)}
              <!-- The task's name on the first line, its state, what waits and since when under it (owner, 2026-12-08):
                   neither cuts the other. Approvals listed below say what waits; the word is for a row that lists none. -->
              <span class="what two"
                ><span class="top"
                  ><span class="name"><Cut text={rest.length === 1 && asked.length === 0 ? name(need) : title(need.lead)} /></span
                  >{#if all.length === 1 && need.kind === "approval"}{@render marks(need)}{/if}</span
                >{#if asked.length === 0 || rest.length > 0 || since}{" "}<span class="sub"
                    >{#if asked.length === 0}<span class="word">{WORD[text.word]}</span>{/if}{#if rest.length > 0}{" "}<span class="line"
                        ><Cut text={rest.length === 1 && asked.length === 0 ? text.line : manyLine(rest)} /></span
                      >{/if}{#if since}<span class="since">{since}</span>{/if}</span
                  >{/if}</span
              >
            </button>
          </div>
          {#if asked.length > 0}
            <ul class="asks">
              {#each asked as each (each.key)}
                {@const ask = askLine(each)}
                {@const about = idOf(each)}
                {@const body = choices(each)}
                <li class="row" class:asks-words={body !== null} data-testid="needs-ask">
                  <button type="button" class="open" title={ask.whole || undefined} onclick={() => onopen(each)}>
                    {#if each.session !== each.lead}
                      <span class="what two" id={about}
                        ><span class="top"><span class="part"><Cut text={title(each.session)} /></span>{@render marks(each)}</span
                        >{" "}<span class="line ask"><Cut text={ask.line} /></span></span
                      >
                    {:else}
                      <span class="what" id={about}
                        ><span class="line ask"><Cut text={ask.line} /></span>{@render marks(each)}</span
                      >
                    {/if}
                  </button>
                  {#if body}{@render picks(each, body, about)}{:else}{@render answers(each, about)}{/if}
                </li>
              {/each}
            </ul>
          {/if}
        {/if}
      </li>
    {/each}
  </ul>
{/if}

{#snippet marks(need: Need)}
  {@const elsewhere = need.what === "tool" ? away(need.request) : ""}
  {@const risk = mark(need.session)}
  {#if elsewhere}<span class="risk away" data-testid="needs-away"><Cut text={elsewhere} /></span>{/if}{#if risk}<span
      class="risk"
      data-testid="needs-risk">{risk}</span
    >{/if}
{/snippet}

<style>
  .skipped {
    padding: var(--sp-2) var(--sp-3);
    color: var(--text-2);
    font: var(--t-small);
  }
  .empty,
  .failed {
    margin: 0;
    padding: var(--sp-2) var(--sp-3);
    color: var(--text-2);
    font: var(--t-small);
  }
  .failed {
    color: var(--danger);
  }
  .group {
    margin: 0;
    padding: var(--sp-1) var(--sp-3);
    color: var(--text-2);
    font: var(--t-caption);
  }
  .all {
    display: flex;
    justify-content: flex-end;
    padding: var(--sp-1) var(--sp-2) 0;
  }
  .split {
    height: 1px;
    margin: var(--sp-2) var(--sp-3);
    background: var(--separator);
  }
  .rows {
    /* The width of a row's leading mark: a small project mark, which the glyph fits in. */
    --lead-w: 18px;
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .task {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
    min-width: 0;
    border-radius: var(--r-sm);
  }
  .row:hover {
    background: var(--hover);
  }
  /* A task's requests sit under its name, lined up with it, their buttons
     apart as buttons in a row are. */
  .asks {
    display: flex;
    flex-direction: column;
    gap: var(--btn-gap);
    margin: 0;
    padding: 0 0 0 calc(var(--lead-w) + var(--sp-2));
    list-style: none;
  }
  .asks .open {
    padding-block: var(--sp-1);
  }
  .open {
    display: flex;
    flex: 1;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
    padding: var(--sp-2) var(--sp-3);
    border: 0;
    border-radius: var(--r-sm);
    background: transparent;
    color: var(--text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .open[aria-current="true"] {
    background: var(--s2);
  }
  .word {
    flex: none;
    color: var(--waits);
    font: var(--t-small);
    white-space: nowrap;
  }
  .what {
    display: flex;
    flex: 1;
    gap: var(--sp-2);
    align-items: baseline;
    min-width: 0;
    white-space: nowrap;
  }
  /* Who asks on the first line, what it asks under it: neither cuts the other. */
  .what.two {
    flex-direction: column;
    align-items: stretch;
    gap: 0;
  }
  .top,
  .sub {
    display: flex;
    gap: var(--sp-2);
    align-items: baseline;
    min-width: 0;
  }
  .two .part {
    max-width: none;
  }
  /* Name and line share a short row by their lengths: neither is cut while there is room. */
  .name,
  .part {
    flex: 0 1 auto;
    min-width: 0;
  }
  /* What a request asks matters more than which part asks: the part's name gives way first. */
  .part {
    max-width: 35%;
    color: var(--text-2);
    font: var(--t-small);
  }
  .line {
    flex: 0 1 auto;
    min-width: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  .line.ask {
    flex-grow: 1;
    color: var(--text);
  }
  /* Warm only where it is a risk (P0-3), as on the task's access chip. */
  .risk,
  .since {
    flex: none;
    font: var(--t-caption);
  }
  .risk {
    color: var(--warn);
  }
  .risk.away {
    flex: 0 1 auto;
    min-width: 0;
  }
  .since {
    margin-left: auto;
    color: var(--text-2);
  }
  .lead {
    display: inline-grid;
    flex: none;
    place-items: center;
    width: var(--lead-w);
  }
  .answers {
    display: flex;
    flex: none;
    gap: var(--btn-gap);
    padding-right: var(--sp-2);
  }
  /* A question's choices under what it asks, lined up with its first letter; long ones wrap. */
  .picks {
    flex-wrap: wrap;
    padding: 0 var(--sp-2) var(--sp-2) calc(var(--sp-3) + var(--lead-w) + var(--sp-2));
  }
  .asks .picks {
    padding-left: var(--sp-3);
  }
  .row.asks-words {
    flex-direction: column;
    align-items: stretch;
  }
</style>
