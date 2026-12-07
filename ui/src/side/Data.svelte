<script lang="ts">
// The side's Data tab (docs/specs/databases.md): what agents and the person
// ran on the work dir's databases, newest first, each with its result. The
// person runs a statement of their own from the field (never checked: they
// are the person); a snapshot line has Undo, which puts that copy back.
import UndoLine from "../kit/UndoLine.svelte";
import type { DbEntry, DbHistory, DbInfo, ProjectId, SessionId } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { useOvra } from "../shell/context";
import { canUndo, cell, dbName, resultLine, SHOWN_ROWS, snapshotText } from "./data";
import { timeOf } from "./logs";

const { project, session }: { project: ProjectId; session: SessionId | null } = $props();

const { transport } = useOvra();

let dbs = $state<DbInfo[]>([]);
let history = $state<DbHistory>({ entries: [], snapshots: [] });
let db = $state<string | null>(null);
let sql = $state("");
let running = $state(false);
let error = $state<string | null>(null);
let undoing = $state(false);

const where = $derived(session ? { project, session } : { project });

async function load(): Promise<void> {
  try {
    const [list, past] = await Promise.all([
      transport.call({ method: "db.list", params: where }),
      transport.call({ method: "db.history", params: where }),
    ]);
    dbs = list.data;
    history = past.data;
    if (!dbs.some((d) => d.id === db)) db = dbs[0]?.id ?? null;
  } catch {
    // An older core, or the task went: nothing new to show.
  }
}

$effect(() => {
  void where;
  void load();
  return transport.onEvent((event) => {
    if (event.type === "db.changed" && event.data.project === project) void load();
  });
});

async function run(): Promise<void> {
  const text = sql.trim();
  if (!db || !text || running) return;
  running = true;
  error = null;
  const last = history.entries[0]?.n ?? -1;
  let failed: string | null = null;
  try {
    await transport.call({ method: "db.run", params: { ...where, db, sql: text } });
    sql = "";
  } catch (e) {
    failed = said(e);
  } finally {
    running = false;
    await load();
  }
  // A statement the database refused is in the list with its error: said once, there.
  const newest = history.entries[0];
  error = failed && !(newest && newest.n > last && newest.error) ? failed : null;
}

/** The core's own words, without its error code in front. */
function said(e: unknown): string {
  return e instanceof CoreError ? e.error.message : e instanceof Error ? e.message : String(e);
}

async function undo(entry: DbEntry): Promise<void> {
  if (!entry.snapshot || undoing) return;
  undoing = true;
  error = null;
  try {
    await transport.call({ method: "db.restore", params: { ...where, snapshot: entry.snapshot } });
  } catch (e) {
    error = said(e);
  } finally {
    undoing = false;
    await load();
  }
}

function keydown(event: KeyboardEvent): void {
  if (event.code === "Enter" && (event.metaKey || event.ctrlKey)) {
    event.preventDefault();
    void run();
  }
}

const many = $derived(dbs.length > 1);
</script>

<section class="data" data-testid="side-data">
  <form
    class="ask"
    onsubmit={(e) => {
      e.preventDefault();
      void run();
    }}
  >
    {#if many}
      <select aria-label="Database" bind:value={db} data-testid="data-db">
        {#each dbs as each (each.id)}<option value={each.id}>{each.display}</option>{/each}
      </select>
    {/if}
    <textarea
      rows="2"
      aria-label="Statement"
      placeholder={db ? `SQL for ${dbName(dbs, db)}` : "SQL"}
      bind:value={sql}
      onkeydown={keydown}
      data-testid="data-sql"
    ></textarea>
    <button type="submit" class="btn sm" title="Run (Mod+Enter)" aria-disabled={running || !sql.trim()}>Run</button>
  </form>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if history.entries.length === 0}
    <p class="none">Nothing run yet</p>
  {:else}
    <ol aria-label="Statements">
      {#each history.entries as entry (entry.n)}
        <li data-testid="data-entry">
          <div class="head">
            <span class="at">{timeOf(entry.at_ms)}</span>
            <span class="who">{entry.who.kind === "person" ? "You" : "Agent"}</span>
            {#if many}<span class="from">{dbName(dbs, entry.db)}</span>{/if}
          </div>
          {#if entry.action === "snapshot" || entry.action === "restore"}
            {#if canUndo(entry, history.snapshots)}
              <UndoLine text={snapshotText(entry, history.snapshots)} busy={undoing} onundo={() => void undo(entry)} testid="data-undo" />
            {:else}
              <p class="note">{snapshotText(entry, history.snapshots)}</p>
            {/if}
          {:else}
            <pre class="sql">{entry.text}</pre>
          {/if}
          {#if entry.error}
            <p class="error">{entry.error}</p>
          {:else if resultLine(entry.rows)}
            <p class="note">{resultLine(entry.rows)}</p>
          {:else if entry.rows && entry.rows.columns.length > 0}
            <div class="table">
              <table>
                <thead><tr>{#each entry.rows.columns as name, i (i)}<th>{name}</th>{/each}</tr></thead>
                <tbody>
                  {#each entry.rows.rows.slice(0, SHOWN_ROWS) as row, r (r)}
                    <tr>{#each row as value, i (i)}<td class:null={value === null}>{cell(value)}</td>{/each}</tr>
                  {/each}
                </tbody>
              </table>
            </div>
            {#if entry.rows.rows.length > SHOWN_ROWS || entry.rows.truncated}
              <p class="note">
                {entry.rows.rows.length > SHOWN_ROWS ? `${entry.rows.rows.length - SHOWN_ROWS} more rows` : ""}{entry
                  .rows.truncated
                  ? " (cut)"
                  : ""}
              </p>
            {/if}
          {/if}
        </li>
      {/each}
    </ol>
  {/if}
</section>

<style>
  .data {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    min-height: 0;
    height: 100%;
  }
  .ask {
    display: flex;
    flex-wrap: wrap;
    gap: var(--gap-ctl);
    align-items: flex-end;
  }
  /* A field as in the other panes: a grey box, no browser border. */
  .ask textarea {
    flex: 1;
    min-width: 12rem;
    padding: var(--sp-2) var(--sp-3);
    color: var(--text);
    font-family: var(--mono);
    font-size: 12px;
    background: var(--s3);
    border: 0;
    border-radius: var(--r-control);
    resize: vertical;
  }
  @media (forced-colors: active) {
    .ask textarea {
      border: 1px solid ButtonText;
    }
  }
  .none,
  .note {
    margin: 0;
    color: var(--text-2);
  }
  .error {
    margin: 0;
    color: var(--danger);
    overflow-wrap: anywhere;
  }
  ol {
    flex: 1;
    min-height: 0;
    margin: 0;
    padding: 0;
    list-style: none;
    overflow: auto;
  }
  li {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    padding: var(--sp-2) 0;
    border-bottom: 1px solid var(--separator);
  }
  .head {
    display: flex;
    gap: var(--sp-2);
    color: var(--text-2);
    font-size: 12px;
  }
  .sql {
    margin: 0;
    font-family: var(--mono);
    font-size: 12px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .table {
    overflow: auto;
    max-height: 20rem;
  }
  table {
    border-collapse: collapse;
    font-family: var(--mono);
    font-size: 12px;
  }
  th,
  td {
    padding: 2px var(--sp-2);
    border: 1px solid var(--separator);
    text-align: left;
    white-space: nowrap;
  }
  th {
    color: var(--text-2);
    font-weight: 500;
  }
  td.null {
    color: var(--text-2);
  }
</style>
