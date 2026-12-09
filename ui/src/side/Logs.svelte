<script lang="ts">
// The side's Logs tab (docs/specs/logs.md): one list of what the task's (or
// the project's) servers, page consoles and long runs wrote, newest at the
// end, read every second and a half while it shows. It follows new lines
// while scrolled to the end. A source menu and Errors narrow it; an error
// line in a task has "Ask the agent to fix", which puts it in the task's
// reply box for the person to send.
import { browserPicks } from "../browser/picks.svelte";
import type { LogEntry, LogSource, ProjectId, SessionId } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { addPage, askText, shownLines, sourceName, timeOf } from "./logs";

const { project, session }: { project: ProjectId; session: SessionId | null } = $props();

const { transport } = useOvra();
const picks = browserPicks(transport);

/** How often new lines are read while the tab shows. */
const EVERY_MS = 1500;
/** Lines the first read brings. */
const FIRST = 500;

let entries = $state<LogEntry[]>([]);
let sources = $state<LogSource[]>([]);
let source = $state<string | null>(null);
let errorsOnly = $state(false);
let list = $state<HTMLOListElement | null>(null);
/** Whether the list is scrolled to its end: new lines keep it there. */
let atEnd = true;

$effect(() => {
  const scope = { project, session: session ?? undefined };
  entries = [];
  sources = [];
  source = null;
  let next: number | null = null;
  let live = true;
  const read = async () => {
    try {
      const params = next === null ? { ...scope, limit: FIRST } : { ...scope, since: next };
      const { data } = await transport.call({ method: "logs.read", params });
      if (!live) return;
      sources = data.sources;
      entries = addPage(entries, data);
      next = data.next;
    } catch {
      // An older core, or the task went: nothing new to show.
    }
  };
  void read();
  const timer = setInterval(() => void read(), EVERY_MS);
  return () => {
    live = false;
    clearInterval(timer);
  };
});

const shown = $derived(shownLines(entries, source, errorsOnly));
const many = $derived(sources.length > 1);

// New lines keep a list that was at its end there.
$effect(() => {
  void shown.length;
  if (list && atEnd) list.scrollTop = list.scrollHeight;
});

function scrolled(): void {
  if (list) atEnd = list.scrollHeight - list.scrollTop - list.clientHeight < 8;
}

function ask(entry: LogEntry): void {
  if (session) picks.ask(session, askText(entry, sourceName(sources, entry.source)));
}
</script>

<section class="logs" data-testid="side-logs">
  <div class="bar">
    {#if many}
      <select aria-label="Source" bind:value={source} data-testid="logs-source">
        <option value={null}>All sources</option>
        {#each sources as each (each.id)}<option value={each.id}>{each.label}{each.ended ? " (ended)" : ""}</option>{/each}
      </select>
    {/if}
    <div class="seg" role="radiogroup" aria-label="Show">
      <button type="button" role="radio" aria-checked={!errorsOnly} onclick={() => (errorsOnly = false)}>All</button>
      <button
        type="button"
        role="radio"
        aria-checked={errorsOnly}
        data-testid="logs-errors"
        onclick={() => (errorsOnly = true)}>Errors</button
      >
    </div>
  </div>
  {#if shown.length === 0}
    <p class="none">{errorsOnly ? "No errors" : "Nothing written yet"}</p>
  {:else}
    <ol bind:this={list} onscroll={scrolled} aria-label="Log lines">
      {#each shown as line (line.n)}
        <li class={line.level}>
          <span class="at">{timeOf(line.at_ms)}</span>
          {#if many && source === null}
            {@const name = sourceName(sources, line.source)}
            <span class="from" title={name}>{name}</span>
          {/if}
          <span class="text">{line.text}</span>
          {#if line.level === "error" && session}
            <button type="button" class="btn quiet sm fix" onclick={() => ask(line)}>Ask the agent to fix</button>
          {/if}
        </li>
      {/each}
    </ol>
  {/if}
</section>

<style>
  .logs {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    min-height: 0;
    height: 100%;
  }
  .bar {
    display: flex;
    gap: var(--gap-ctl);
    align-items: center;
  }
  .seg > button {
    padding-inline: var(--sp-2);
  }
  .none {
    margin: 0;
    color: var(--text-2);
  }
  ol {
    flex: 1;
    min-height: 0;
    margin: 0;
    padding: 0;
    list-style: none;
    overflow: auto;
    font-family: var(--mono);
    font-size: 12px;
  }
  li {
    display: flex;
    flex-wrap: wrap;
    gap: 0 var(--sp-2);
    align-items: baseline;
    padding: 2px 0;
    border-bottom: 1px solid var(--separator);
  }
  .at,
  .from {
    color: var(--text-2);
  }
  .at {
    flex: none;
  }
  /* A long source name (a long run's command, a page's address) is cut,
     never the line: it took the row and left the text a letter wide. */
  .from {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 18ch;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* Too little room left beside the time: the text takes a row of its own. */
  .text {
    flex: 1 1 24ch;
    min-width: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  li.error .text {
    color: var(--danger);
  }
  li.warning .text {
    color: var(--warn);
  }
  li.debug .text {
    color: var(--text-2);
  }
  .fix {
    font-family: var(--font);
  }
</style>
