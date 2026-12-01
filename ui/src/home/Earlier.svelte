<script lang="ts">
// Earlier tasks, a sheet over the board (H6): the project's tasks by day,
// newest first, with one search field. A row opens its task in the sheet,
// back on the board if it was archived. Archive acts at once, with Undo.
import { untrack } from "svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { isBusy } from "../agents/status";
import { byDay, timeLabel } from "../history/days";
import ResultLine from "../kit/ResultLine.svelte";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD, WORD_GLYPH, word } from "../kit/status";
import type { HistoryEntry, ProjectId, SessionInfo } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { PAUSE_MS, PastTasks } from "./past.svelte";

let { project }: { project: ProjectId } = $props();

const { transport, workspace } = useOvra();
const sessions = agentSessions(transport);
// svelte-ignore state_referenced_locally
const past = new PastTasks(transport, project);

/** The last archive, until the next one or Undo. */
let archived = $state<{ id: string; title: string } | null>(null);
let undone = $state<string | null>(null);

/** A Coordinator's workers are on its own row. */
const tasks = $derived(
  past.entries.filter((e) => {
    const role = sessions.roles.get(e.session.id);
    return !(role?.kind === "worker" && role.coordinator !== null);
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

function wordOf(s: SessionInfo) {
  const live = sessions.byId.get(s.id) ?? s;
  return word(live.status, sessions.reviews.get(s.id)?.state ?? null, null);
}

function open(entry: HistoryEntry): void {
  sessions.reopen(entry.session.id);
  workspace.openSheet({ kind: "task", session: entry.session.id, tab: "conversation" });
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
</script>

<section class="earlier" aria-labelledby="earlier-title">
  <header>
    <h2 id="earlier-title">Earlier tasks</h2>
    <input type="search" placeholder="Search earlier tasks" aria-label="Search earlier tasks" bind:value={past.query} />
  </header>
  {#if archived}
    <div class="done">
      <ResultLine text={`Archived "${archived.title}".`} />
      <button type="button" class="btn sm" onclick={undo}>Undo</button>
    </div>
  {:else if undone}
    <div class="done"><ResultLine text={undone} /></div>
  {/if}
  <div class="list">
    {#if past.error}
      <p class="quiet" role="alert">{past.error}</p>
    {:else if !past.loading && tasks.length === 0}
      <p class="quiet">{past.query.trim() ? "No task has these words." : "No earlier tasks in this project."}</p>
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
                {WORD[w]}{sessions.closed.has(s.id) ? " · Archived" : ""}
                <span class="time">{timeLabel(s.active_ms ?? s.started_ms)}</span>
              </span>
            </button>
            {#if !sessions.closed.has(s.id) && !isBusy(live.status) && live.status.state !== "queued"}
              <button type="button" class="btn quiet sm" onclick={() => archive(live)}>Archive</button>
            {/if}
          </li>
        {/each}
      </ul>
    {/each}
  </div>
</section>

<style>
  .earlier {
    display: flex;
    flex-direction: column;
    gap: var(--gap-group);
    height: 100%;
    min-height: 0;
    padding: var(--pad-dialog);
  }
  header {
    display: flex;
    align-items: center;
    gap: var(--gap-group);
  }
  h2 {
    margin: 0;
    font: var(--t-title2);
  }
  input {
    flex: 1;
    min-width: 0;
    height: var(--ctl);
    padding: 0 var(--sp-4);
    color: var(--text);
    font: var(--t-small);
    background: var(--s3);
    border: 1px solid var(--separator);
    border-radius: var(--r-control);
  }
  .done {
    display: flex;
    align-items: center;
    gap: var(--gap-ctl);
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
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
    background: var(--s2);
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
