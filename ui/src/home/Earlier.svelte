<script lang="ts">
// Earlier tasks, a sheet over the board (H6): the project's tasks by day,
// newest first, with one search field. A row opens its task in the sheet,
// back on the board if it was archived. Archive acts at once, with Undo.
// Above them, the person's own conversations from a terminal
// (docs/specs/terminal-sessions.md): one continues here as a task.
import { untrack } from "svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { isBusy } from "../agents/status";
import { approvalQueue } from "../approvals/queue.svelte";
import { taskBoards } from "../board/boards.svelte";
import { byDay, dayLabel, timeLabel } from "../history/days";
import ResultLine from "../kit/ResultLine.svelte";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD, WORD_GLYPH, word, wordStatus } from "../kit/status";
import UndoLine from "../kit/UndoLine.svelte";
import type { HistoryEntry, ProjectId, SessionInfo, TerminalConversation } from "../lib/protocol";
import { liveNeeds } from "../needs/live.svelte";
import Sheet from "../sheet/Sheet.svelte";
import { useOvra } from "../shell/context";
import EmptyState from "../shell/EmptyState.svelte";
import Icon from "../shell/Icon.svelte";
import { cards, factsOf } from "./cards";
import { FromTerminal } from "./from-terminal.svelte";
import { PAUSE_MS, PastTasks } from "./past.svelte";

let { project }: { project: ProjectId } = $props();

const { transport, workspace } = useOvra();
const sessions = agentSessions(transport);
// svelte-ignore state_referenced_locally
const past = new PastTasks(transport, project);
// svelte-ignore state_referenced_locally
const terminal = new FromTerminal(transport, project);
void terminal.load();
const fromTerminal = $derived(terminal.matching(past.query));
/** The conversation being taken in, so a second press does nothing. */
let taking = $state<string | null>(null);

/** The last archive, until the next one or Undo. */
let archived = $state<{ id: string; title: string } | null>(null);
let undone = $state<string | null>(null);

/**
 * A Coordinator's workers are on its own row. A task still in the list is
 * there already: it is shown here only when a search finds it.
 */
const tasks = $derived(
  past.entries.filter((e) => {
    const role = sessions.roles.get(e.session.id);
    if (role?.kind === "worker" && role.coordinator !== null) return false;
    return past.query.trim() !== "" || !shown.has(e.session.id);
  }),
);
const groups = $derived(byDay(tasks, Date.now()));

$effect(() => {
  const words = past.query;
  if (words === "") {
    untrack(() => void past.search(words));
    return;
  }
  const timer = setTimeout(() => untrack(() => void past.search(words)), PAUSE_MS);
  return () => clearTimeout(timer);
});

// A task still in the list (found by a search) says what the list says: a Coordinator whose parts work or wait is not "Stopped".
const approvals = approvalQueue(transport);
const boards = taskBoards(transport);
const waiting = liveNeeds(transport);
// svelte-ignore state_referenced_locally
const shown = $derived(
  new Map(cards(factsOf(sessions, approvals, boards, project, waiting.list)).map((c) => [c.id, c])),
);

function wordOf(s: SessionInfo) {
  const card = shown.get(s.id);
  if (card) return card.word;
  const live = sessions.byId.get(s.id) ?? s;
  return word(wordStatus(live), sessions.reviews.get(s.id)?.state ?? null, null);
}

function open(entry: HistoryEntry): void {
  sessions.reopen(entry.session.id);
  workspace.openTask(entry.session.id);
}

async function continueHere(c: TerminalConversation): Promise<void> {
  if (taking) return;
  taking = c.id;
  try {
    const info = await sessions.takeFromTerminal(project, c.id);
    terminal.taken(c.id);
    workspace.openTask(info.id);
  } catch (err) {
    terminal.error = `Could not continue it here: ${err instanceof Error ? err.message : String(err)}`;
  } finally {
    taking = null;
  }
}

async function archive(s: SessionInfo): Promise<void> {
  undone = null;
  await sessions.close(s.id);
  archived = { id: s.id, title: s.title };
}

function undo(): void {
  if (!archived) return;
  sessions.reopen(archived.id);
  undone = `"${archived.title}" is back on the board.`;
  archived = null;
}
/** No task of the project at all and nothing from the terminal: nothing to search either. */
const nothing = $derived(
  !past.loading && !past.error && !past.query.trim() && past.entries.length === 0 && fromTerminal.length === 0,
);
</script>

<Sheet label="Earlier tasks">
  {#snippet tabs()}
    <!-- Nothing to search: no field, only the calm line below. -->
    {#if !nothing}
      <input type="search" placeholder="Search earlier tasks" aria-label="Search earlier tasks" bind:value={past.query} />
    {/if}
  {/snippet}
  {#snippet body()}
  {#if archived}
    <div class="done">
      <UndoLine text={`Archived "${archived.title}".`} onundo={undo} />
    </div>
  {:else if undone}
    <div class="done"><ResultLine text={undone} /></div>
  {/if}
  <div class="list">
    {#if terminal.error}<p class="quiet" role="alert">{terminal.error}</p>{/if}
    {#if fromTerminal.length > 0}
      <h3 id="earlier-from-terminal">From the terminal</h3>
      <ul aria-labelledby="earlier-from-terminal">
        {#each fromTerminal as c (c.id)}
          <li>
            <button type="button" class="row" disabled={taking !== null} onclick={() => continueHere(c)}>
              <span class="title" title={c.title}>{c.title}</span>
              <span class="meta">
                <Icon name="terminal" small />
                <span class="time">{dayLabel(c.active_ms, Date.now())}, {timeLabel(c.active_ms)}</span>
              </span>
            </button>
            <button type="button" class="btn quiet sm" disabled={taking !== null} onclick={() => continueHere(c)}
              >Continue here</button
            >
          </li>
        {/each}
      </ul>
    {/if}
    {#if past.error}
      <p class="quiet" role="alert">{past.error}</p>
    {:else if !past.loading && tasks.length === 0 && fromTerminal.length === 0}
      {#if nothing}
        <EmptyState centred testid="earlier-empty" headline="No earlier tasks" line="Finished tasks come here once they are archived." />
      {:else}
        <p class="quiet">{past.query.trim() ? "No task has these words." : "No earlier tasks in this project."}</p>
      {/if}
    {/if}
    {#each groups as group (group.label)}
      <h3>{group.label}</h3>
      <ul>
        {#each group.entries as entry (entry.session.id)}
          {@const s = entry.session}
          {@const w = wordOf(s)}
          {@const live = sessions.byId.get(s.id) ?? s}
          <li>
            <button type="button" class="row" onclick={() => open(entry)}>
              <span class="title" title={s.title}>{s.title || "Untitled task"}</span>
              {#if entry.snippet}<span class="snippet">{entry.snippet.text}</span>{/if}
              <span class="meta">
                <StatusGlyph kind={WORD_GLYPH[w].kind} still={WORD_GLYPH[w].still} />
                <!-- Without search words every row is archived: only a search's rows say it. -->
                {WORD[w]}{past.query.trim() && sessions.closed.has(s.id) ? " · Archived" : ""}
                <span class="time">{timeLabel(s.active_ms ?? s.started_ms)}</span>
              </span>
            </button>
            {#if !sessions.closed.has(s.id) && !isBusy(live.status) && live.status.state !== "queued"}
              <button type="button" class="btn quiet sm archive" onclick={() => archive(live)}>Archive</button>
            {/if}
          </li>
        {/each}
      </ul>
    {/each}
  </div>
  {/snippet}
</Sheet>

<style>
  /* The field, the list and the result line keep to one reading column in
     the middle of the sheet, as a conversation does, not the sheet's width. */
  input,
  .done,
  .list {
    box-sizing: border-box;
    width: 100%;
    max-width: var(--read-w);
    margin-inline: auto;
  }
  /* The sheet pads the field already: its column is the list's less those pads. */
  input {
    max-width: calc(var(--read-w) - 2 * var(--pad-panel));
    display: block;
    margin-bottom: var(--sp-2);
    height: var(--ctl);
    padding: 0 var(--sp-3);
    color: var(--text);
    font: var(--t-small);
    background: var(--s3);
    border: 0;
    border-radius: var(--r-control);
  }
  .done {
    display: flex;
    padding: var(--sp-2) var(--pad-panel) 0;
    align-items: center;
    gap: var(--gap-ctl);
  }
  .list {
    padding: 0 var(--pad-panel) var(--pad-panel);
  }
  h3 {
    margin: var(--sp-4) 0 var(--sp-1);
    color: var(--text-2);
    font: var(--t-caption);
    font-weight: 600;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: var(--gap-ctl);
  }
  .row {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--sp-1);
    min-width: 0;
    padding: var(--sp-2) var(--sp-3);
    color: var(--text);
    font: inherit;
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
  }
  .row:hover {
    background: var(--hover);
  }
  /* Archive shows on the row under the pointer or the keyboard, not on every row. */
  @media (hover: hover) {
    li:not(:hover):not(:focus-within) .archive {
      opacity: 0;
    }
  }
  .title,
  .snippet {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .title {
    font: var(--t-body);
  }
  .snippet,
  .meta,
  .quiet {
    color: var(--text-2);
    font: var(--t-small);
  }
  .meta {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    font-variant-numeric: tabular-nums;
  }
  .time {
    margin-left: auto;
  }
  .quiet {
    margin: 0;
  }
</style>
