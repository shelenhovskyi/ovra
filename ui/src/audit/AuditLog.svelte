<script lang="ts">
// The audit log, a main-area view: the open project's entries, newest
// first, updated live. It opens on the newest page; "Load older" at the end
// of the list reads the page before. It only reads: the core offers no way
// to edit or remove an entry. The shell opens it ("Audit log" command).
// "Save as…" writes the whole log, every page, as Markdown in the project.
import { tick, untrack } from "svelte";
import SaveMarkdown from "../agents/SaveMarkdown.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { announce } from "../kit/announce.svelte";
import { inside } from "../kit/inside";
import { useOvra } from "../shell/context";
import EmptyState from "../shell/EmptyState.svelte";
import ViewFrame from "../shell/ViewFrame.svelte";
import { callLine, describe, FILTERS, type Filter, shortWhen, shows, verbOf, when } from "./describe";
import { logFileName, logMarkdown, wholeLog } from "./export";
import { AuditTrail } from "./trail.svelte";

const { transport, workspace } = useOvra();
const trail = new AuditTrail(transport);
const sessions = agentSessions(transport);

let filter = $state<Filter>("all");
/** The rows the person opened to read who allowed them and their whole input. */
let open = $state<number[]>([]);
let list = $state<HTMLElement>();
/** Read out when older entries arrive. */
let olderNote = $state("");

const shown = $derived(
  trail.entries
    .filter((entry) => shows(filter, entry))
    .reverse()
    .map((entry) => {
      const event = entry.event;
      const described = describe(entry);
      // A call reads as what it did and on what; anything else as its title.
      const verb = event.kind === "tool_decided" ? (event.allowed ? verbOf(event.tool) : "Refused") : null;
      const line = event.kind === "tool_decided" ? callLine(event.tool, described.input) : null;
      return { entry, ...described, verb, line };
    }),
);
/** Rows of one session in a run, under its name: who did it is said once. */
const runs = $derived(
  shown.reduce<{ session: string | null; rows: typeof shown }[]>((out, row) => {
    const last = out.at(-1);
    if (last && last.session === row.entry.session) last.rows.push(row);
    else out.push({ session: row.entry.session, rows: [row] });
    return out;
  }, []),
);

function toggle(seq: number): void {
  open = open.includes(seq) ? open.filter((s) => s !== seq) : [...open, seq];
}

$effect(() => () => trail.dispose());

// Read the log, and again for another project.
$effect(() => {
  const project = workspace.project?.id ?? null;
  // Only the project: reading the log must not run it again.
  untrack(() => void trail.show(project));
});

async function loadOlder(): Promise<void> {
  const added = await trail.loadOlder();
  if (added > 0) olderNote = `${added} older ${added === 1 ? "entry" : "entries"} loaded.`;
  await tick();
  // At the start of the log the button goes; focus stays in the sheet, on its title.
  const view = list?.closest<HTMLElement>("[role=dialog]");
  if (view && !view.contains(document.activeElement)) view.querySelector<HTMLElement>("h2")?.focus();
}

function who(session: string | null): string {
  return session ? sessions.name(session) : "Project";
}

/** The whole log as Markdown while its save box is open; null when closed. */
let saving = $state<{ text: string; at: Date } | null>(null);
let reading = $state(false);
let saveError = $state<string | null>(null);

async function saveAs(): Promise<void> {
  const project = workspace.project;
  if (!project || reading) return;
  reading = true;
  saveError = null;
  try {
    const at = new Date();
    const entries = await wholeLog(transport, project.id);
    saving = { text: logMarkdown(project.name, entries, (s) => sessions.name(s), at), at };
  } catch (err) {
    saveError = `The log could not be read: ${err instanceof Error ? err.message : String(err)}`;
  } finally {
    reading = false;
  }
}
</script>

<ViewFrame testid="audit">
  {#snippet tools()}
    {#if trail.entries.length > 0 || trail.loading}
      <!-- Nothing to filter in an empty log. -->
      <div class="chips" role="radiogroup" aria-label="Show">
        {#each Object.entries(FILTERS) as [value, { label }] (value)}
          <button
            type="button"
            role="radio"
            class="btn quiet sm"
            aria-checked={filter === value}
            data-testid="audit-filter-{value}"
            onclick={() => (filter = value as Filter)}>{label}</button
          >
        {/each}
      </div>
      <span class="save">
        <button
          type="button"
          class="btn quiet sm"
          aria-busy={reading}
          aria-expanded={saving !== null}
          data-testid="audit-save"
          onclick={() => (saving ? (saving = null) : void saveAs())}>Save as…</button
        >
        {#if saving && workspace.project}
          {@const text = saving.text}
          <div class="place" {@attach inside}>
            <SaveMarkdown
              project={workspace.project.id}
              name={logFileName(saving.at)}
              text={() => text}
              onclose={() => (saving = null)}
              onsaved={(path) => {
                saving = null;
                announce(`Saved as ${path}`);
              }}
            />
          </div>
        {/if}
      </span>
    {/if}
    {#if saveError}<p class="error" role="alert">{saveError}</p>{/if}
  {/snippet}
  <div class="log" bind:this={list}>
    {#if trail.error}
      <p class="error" role="alert">The audit log could not be read: {trail.error}</p>
    {/if}
    {#if !workspace.project}
      <EmptyState centred headline="No project open" line="Open a project to see what its agents did." />
    {:else if shown.length === 0 && trail.loading}
      <p class="muted note" data-testid="audit-empty">Loading the audit log…</p>
    {:else if shown.length === 0 && trail.entries.length === 0}
      <EmptyState
        centred
        testid="audit-empty"
        headline="Nothing recorded yet"
        line="Agent starts, approvals and tool calls appear here."
      />
    {:else if shown.length === 0}
      <p class="muted note" data-testid="audit-empty">No entries match.</p>
    {:else}
      <p class="muted note">What agents did and who allowed it. Open a row to see who. Append-only, without file contents or tokens.</p>
      <div class="entries" aria-label="Audit entries, newest first" role="group">
        {#each runs as run (run.rows[0]?.entry.seq)}
          <section class="run">
          <h3 class="who" title={who(run.session)}>{who(run.session)}</h3>
          <ol>
          {#each run.rows as row (row.entry.seq)}
            {@const shownWhole = open.includes(row.entry.seq)}
            <li class="entry {row.tone}" data-testid="audit-entry">
              <button type="button" class="row" aria-expanded={shownWhole} onclick={() => toggle(row.entry.seq)}>
                {#if row.verb}
                  <span class="verb">{row.verb}</span>
                  <code class="input" class:whole={shownWhole}>{row.line}</code>
                {:else}
                  <span class="title">{row.title}</span>
                {/if}
                <time datetime={new Date(row.entry.at_ms).toISOString()} title={when(row.entry.at_ms)}
                  >{shortWhen(row.entry.at_ms)}</time
                >
              </button>
              {#if shownWhole}
                <div class="open">
                  <p class="detail">{row.detail}</p>
                  {#if row.input && !row.verb}<pre>{row.input}</pre>{/if}
                  {#if row.raw}
                    <details>
                      <summary>Details</summary>
                      <pre>{row.raw}</pre>
                    </details>
                  {/if}
                </div>
              {/if}
            </li>
          {/each}
          </ol>
          </section>
        {/each}
      </div>
    {/if}
    {#if workspace.project && trail.older}
      <p class="more">
        <span class="muted">Older entries are not loaded yet.</span>
        <button class="btn sm" type="button" data-testid="audit-older" aria-busy={trail.loadingOlder} onclick={() => void loadOlder()}>
          {trail.loadingOlder ? "Loading…" : "Load older"}
        </button>
      </p>
    {/if}
    <p class="visually-hidden" role="status" data-testid="audit-older-note">{olderNote}</p>
  </div>
</ViewFrame>

<style>
  .log {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }
  .muted {
    color: var(--text-2);
    font: var(--t-small);
  }
  .note {
    margin: var(--sp-1) var(--pad-panel) var(--sp-2);
  }
  /* One row of quiet chips, all one height; the chosen one is filled. */
  /* The save box opens under its button, inside the sheet. */
  .save {
    position: relative;
  }
  .place {
    position: absolute;
    top: 100%;
    right: 0;
    z-index: 3;
    width: min(360px, 80vw);
    margin-top: var(--sp-1);
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-1);
    width: 100%;
  }
  .chips > :global(:is(.btn, #kit)) {
    padding-inline: var(--sp-2);
  }
  .chips > :global(:is(.btn, #kit)[aria-checked="true"]) {
    background: var(--sel);
    color: var(--text);
  }
  button[aria-busy="true"] {
    cursor: progress;
    opacity: 0.6;
  }
  summary {
    width: fit-content;
    cursor: default;
  }
  .error {
    color: var(--danger);
    margin: var(--sp-2) var(--pad-panel);
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .entries {
    display: flex;
    flex-direction: column;
    padding: var(--sp-1) var(--pad-panel) var(--sp-4);
  }
  .who {
    margin: var(--sp-3) 0 var(--sp-1);
    overflow: hidden;
    color: var(--text-2);
    font: var(--t-caption);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .run:first-child .who {
    margin-top: 0;
  }
  ol {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .entry {
    margin: 0 calc(-1 * var(--sp-2));
  }
  /* One line: the verb, its input cut at the end, the time. */
  .row {
    display: grid;
    grid-template-columns: 5.5em minmax(0, 1fr) auto;
    gap: var(--sp-3);
    align-items: baseline;
    width: 100%;
    padding: var(--sp-1) var(--sp-2);
    color: var(--text);
    font: var(--t-small);
    text-align: left;
    background: none;
    border: 0;
    border-radius: var(--r-sm);
  }
  .row:hover {
    background: var(--s2);
  }
  .title {
    grid-column: 1 / 3;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .verb {
    overflow: hidden;
    color: var(--text-2);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .refused .verb,
  .refused .title {
    color: var(--danger);
  }
  .warn .title {
    color: var(--warn);
  }
  .input {
    overflow: hidden;
    font: 400 13px / 18px var(--mono);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .input.whole {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  time {
    color: var(--text-3);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .open {
    padding: 0 var(--sp-2) var(--sp-2) calc(5.5em + var(--sp-3) + var(--sp-2));
    color: var(--text-2);
    font: var(--t-small);
  }
  .detail {
    margin: 0;
  }
  details {
    margin-top: 2px;
  }
  pre {
    margin: var(--sp-1) 0 0;
    max-height: 8em;
    overflow: auto;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font: 13px / 18px var(--mono);
    color: var(--text);
    background: var(--s2);
    padding: var(--sp-2);
    border-radius: var(--r-sm);
  }
  @media (forced-colors: active) {
    .chips [aria-checked="true"] {
      outline: 1px solid Highlight;
    }
  }
</style>
