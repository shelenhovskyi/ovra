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
import type { AuditEntry } from "../lib/protocol";
import { useOvra } from "../shell/context";
import EmptyState from "../shell/EmptyState.svelte";
import Icon from "../shell/Icon.svelte";
import ViewFrame from "../shell/ViewFrame.svelte";
import { FILTERS, type Filter, shows, when } from "./describe";
import { logFileName, logMarkdown, wholeLog } from "./export";
import { gather, type Look, type Shown, worthALook } from "./rows";
import { AuditTrail } from "./trail.svelte";

const { transport, workspace } = useOvra();
const trail = new AuditTrail(transport);
const sessions = agentSessions(transport);

let filter = $state<Filter>("all");
/** The rows the person opened to read who allowed them and their whole input. */
let open = $state<number[]>([]);
/** Folds of routine steps the person opened, by their newest entry. */
let unfolded = $state<number[]>([]);
let list = $state<HTMLElement>();
/** Read out when older entries arrive. */
let olderNote = $state("");

/** What an entry belongs to: its task (every agent of it, and its board), else its session, else the project. */
function groupOf(entry: AuditEntry): string {
  const role = entry.session ? sessions.roles.get(entry.session) : undefined;
  if (role) return `task:${role.task}`;
  if (entry.event.kind === "board_entry") return `task:${entry.event.task}`;
  // Each quick answer runs as its own short session (`coordinator-answer-3`): one heading for all.
  if (entry.session && /^coordinator-answer-\d+$/.test(entry.session)) return "answers";
  return entry.session ? `session:${entry.session}` : "project";
}

/** A task's title as the list shows it: its coordinator's, or its one agent's. */
function groupTitle(key: string, entry: AuditEntry): string {
  if (key === "project") return "Project";
  if (key === "answers") return "The Coordinator's quick answers";
  if (key.startsWith("task:")) {
    const task = key.slice(5);
    const ids = [...sessions.roles].filter(([, r]) => r.task === task);
    const id = (ids.find(([, r]) => r.kind === "coordinator") ?? ids[0])?.[0];
    const title = id ? sessions.byId.get(id)?.title : undefined;
    if (title) return title;
  }
  return entry.session ? sessions.name(entry.session) : "A task";
}

/** Which of a task's agents did it. */
function agentOf(entry: AuditEntry): string | null {
  const role = entry.session ? sessions.roles.get(entry.session) : undefined;
  if (role?.kind === "worker") return sessions.partTitle(entry.session ?? "") ?? role.name;
  return role?.kind === "coordinator" ? "Coordinator" : null;
}

const groups = $derived(
  gather(trail.entries.filter((e) => shows(filter, e)).reverse(), {
    fold: filter === "all",
    groupOf,
    titleOf: groupTitle,
    agentOf,
  }),
);
const look = $derived(worthALook(groups));
const count = $derived(groups.reduce((n, g) => n + g.items.length, 0) + look.length);

function toggle(seq: number): void {
  open = open.includes(seq) ? open.filter((s) => s !== seq) : [...open, seq];
}

function toggleFold(seq: number): void {
  unfolded = unfolded.includes(seq) ? unfolded.filter((s) => s !== seq) : [...unfolded, seq];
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

{#snippet stamp(row: Shown, agents: boolean)}
  {#if agents}<span class="agent" title={row.agent ?? undefined}>{row.agent ?? ""}</span>{/if}
  <time datetime={new Date(row.entry.at_ms).toISOString()} title={when(row.entry.at_ms)}>{row.time}</time>
{/snippet}

{#snippet entryRow(row: Shown, folded: boolean, agents: boolean, note: string | null = null, many: Look | null = null)}
  {@const whole = open.includes(row.entry.seq)}
  {@const slash = row.icon === "file" && row.code ? row.code.lastIndexOf("/") + 1 : 0}
  <li class="entry {row.tone}" class:folded data-testid="audit-entry">
    <button type="button" class="row" aria-expanded={whole} onclick={() => toggle(row.entry.seq)}>
      <span class="glyph"><Icon name={row.icon} small /></span>
      <span class="text" class:whole>
        {#if row.lead}<span class="lead">{row.lead}</span>{/if}
        {#if row.code}<code class="code"
            >{#if slash > 0}<span class="dir">{row.code.slice(0, slash)}</span>{row.code.slice(slash)}{:else}{row.code}{/if}</code
          >{/if}
        {#if row.quote}<q class="quote">{row.quote}</q>{/if}
      </span>
      {@render stamp(row, agents)}
    </button>
    {#if note}<p class="where">{note}</p>{/if}
    {#if many}
      <button
        type="button"
        class="where times"
        aria-expanded={unfolded.includes(row.entry.seq)}
        onclick={() => toggleFold(row.entry.seq)}>{many.where} · {many.all.length} times</button
      >
    {/if}
    {#if whole}
      <div class="open">
        <p class="detail">{row.described.detail}</p>
        {#if row.described.input && row.described.input !== row.code && row.described.input !== row.quote}<pre
            >{row.described.input}</pre>{/if}
        {#if row.described.raw}
          <details>
            <summary>Details</summary>
            <pre>{row.described.raw}</pre>
          </details>
        {/if}
      </div>
    {/if}
  </li>
{/snippet}

<ViewFrame testid="audit">
  {#snippet tools()}
    {#if trail.entries.length > 0 || trail.loading}
      <!-- Nothing to filter in an empty log. -->
      <div class="filters"><div class="seg" role="radiogroup" aria-label="Show">
        {#each Object.entries(FILTERS) as [value, { label }] (value)}
          <button
            type="button"
            role="radio"
            aria-checked={filter === value}
            data-testid="audit-filter-{value}"
            onclick={() => (filter = value as Filter)}>{label}</button
          >
        {/each}
      </div></div>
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
    {:else if count === 0 && trail.loading}
      <p class="muted note" data-testid="audit-empty">Loading the audit log…</p>
    {:else if count === 0 && trail.entries.length === 0}
      <EmptyState
        centred
        testid="audit-empty"
        headline="Nothing recorded yet"
        line="Agent starts, approvals and tool calls appear here."
      />
    {:else if count === 0}
      <p class="muted note" data-testid="audit-empty">No entries match.</p>
    {:else}
      <div class="entries" aria-label="Audit entries, newest first" role="group">
        {#if look.length > 0}
          <section class="look" aria-labelledby="audit-look" data-testid="audit-look">
            <h3 id="audit-look">Worth a look</h3>
            <ol>
              {#each look as item (item.row.entry.seq)}
                {#if item.all.length === 1}
                  {@render entryRow(item.row, false, false, item.where)}
                {:else}
                  {@const opened = unfolded.includes(item.row.entry.seq)}
                  {@render entryRow(item.row, false, false, null, item)}
                  {#if opened}
                    {#each item.all.slice(1) as one (one.row.entry.seq)}{@render entryRow(one.row, true, false, one.task)}{/each}
                  {/if}
                {/if}
              {/each}
            </ol>
          </section>
        {/if}
        {#each groups.filter((g) => g.items.length > 0) as group (group.key)}
          <section class="group" class:agents={group.agents} data-testid="audit-group">
            <h3 title={group.title}>{group.title}</h3>
            <ol>
              {#each group.items as item (item.row.entry.seq)}
                {#if item.fold}
                  {@const opened = unfolded.includes(item.row.entry.seq)}
                  <li class="entry fold" data-testid="audit-fold">
                    <button type="button" class="row" aria-expanded={opened} onclick={() => toggleFold(item.row.entry.seq)}>
                      <span class="glyph" class:turned={opened}><Icon name="chevron-right" small /></span>
                      <span class="text"><span class="lead">{item.row.lead}</span></span>
                      {@render stamp(item.row, group.agents)}
                    </button>
                  </li>
                  {#if opened}
                    {#each item.fold as row (row.entry.seq)}{@render entryRow(row, true, group.agents)}{/each}
                  {/if}
                {:else}
                  {@render entryRow(item.row, false, group.agents)}
                {/if}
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
  /* The filters take the bar's room; Save as… keeps to the end. */
  .filters {
    flex: 1;
    min-width: 0;
  }
  .seg > button {
    padding-inline: var(--sp-2);
  }
  button[aria-busy="true"] {
    cursor: progress;
    opacity: 0.6;
  }
  summary {
    width: fit-content;
    cursor: pointer;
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
    gap: var(--sp-4);
    padding: var(--sp-2) var(--pad-panel) var(--sp-4);
  }
  /* Refused steps and ones without a sandbox, from every task: the one place that asks for a look. */
  .look {
    padding: var(--sp-2) var(--sp-3);
    background: var(--warn-soft);
    border: 1px solid color-mix(in srgb, var(--warn) 35%, transparent);
    border-radius: var(--r-md);
  }
  .look h3 {
    color: var(--warn);
    font: var(--t-small);
    font-weight: 600;
  }
  .where {
    display: block;
    margin: 0 0 var(--sp-1) calc(var(--sp-4) + var(--sp-4));
    overflow: hidden;
    color: var(--text-2);
    font: var(--t-caption);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .where.times {
    min-height: 24px;
    padding: 0;
    background: none;
    border: 0;
    cursor: pointer;
  }
  .where.times:hover {
    color: var(--text);
  }
  /* A task, named once. */
  h3 {
    margin: 0 0 var(--sp-1);
    overflow: hidden;
    color: var(--text);
    font: var(--t-body);
    font-weight: 600;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  ol {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .entry {
    margin: 0 calc(-1 * var(--sp-2));
  }
  /* One line: the kind's icon, what happened, the agent when it changes, the time. */
  .row {
    display: grid;
    /* Fixed agent and time columns, so every row of a task lines up. */
    grid-template-columns: 16px minmax(0, 1fr) minmax(2.75em, auto);
    gap: var(--sp-2);
    align-items: center;
    width: 100%;
    min-height: 28px;
    padding: 2px var(--sp-2);
    color: var(--text);
    font: var(--t-small);
    text-align: left;
    background: none;
    border: 0;
    border-radius: var(--r-sm);
  }
  .agents .row {
    grid-template-columns: 16px minmax(0, 1fr) 8.5em minmax(2.75em, auto);
  }
  .row:hover {
    background: var(--hover);
  }
  .glyph {
    display: flex;
    color: var(--text-3);
  }
  .glyph.turned {
    transform: rotate(90deg);
  }
  .text {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .text.whole {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .lead + .code,
  .lead + .quote,
  .code + .quote {
    margin-left: 0.4em;
  }
  .code {
    font: 400 13px / 18px var(--mono);
  }
  .dir {
    color: var(--text-3);
  }
  .quote {
    color: var(--text-2);
  }
  /* Small text: text-2 keeps it over 4.5:1 (WCAG AA); text-3 was about 3.6:1. */
  .agent {
    color: var(--text-2);
    font: var(--t-caption);
    font-weight: 400;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  time {
    text-align: right;
    color: var(--text-2);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .person .glyph {
    color: var(--accent);
  }
  .refused .glyph,
  .refused .lead {
    color: var(--danger);
  }
  .warn .glyph,
  .warn .lead {
    color: var(--warn);
  }
  .fold .row,
  .folded .row {
    color: var(--text-2);
  }
  .folded .row {
    padding-left: calc(var(--sp-4) + var(--sp-2) * 2);
  }
  .open {
    padding: 0 var(--sp-2) var(--sp-2) calc(var(--sp-4) + var(--sp-2) * 2);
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
</style>
