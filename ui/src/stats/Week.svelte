<script lang="ts">
// This week (docs/specs/week-overview.md): the project's last 7 or 30 days
// from git and the activity log, a heatmap of 12 weeks, the files changed
// most, and Look back with an agent. A sheet the person opens; it only
// reads, until they press Add on a suggestion.
import { untrack } from "svelte";
import { showCode } from "../code/show";
import { announce } from "../kit/announce.svelte";
import type { Week } from "../lib/protocol";
import { useOvra } from "../shell/context";
import ViewFrame from "../shell/ViewFrame.svelte";
import { lookBackFor, takeLookBackAsk } from "./commands";
import { type Cell, cellTitle, count, dayOf, gitLine, heatWeeks, linesLine, offsetMinutes } from "./week";

const { transport, workspace } = useOvra();

let days = $state<7 | 30>(7);
let week = $state<Week | null>(null);
let error = $state<string | null>(null);
let today = $state(0);

const project = $derived(workspace.project);
const look = $derived(project ? lookBackFor(transport, project.id) : null);
const weeks = $derived(week ? heatWeeks(week.days, today) : []);
const workDays = $derived(week?.days.length ?? 0);

let latest = 0;
async function read(id: string, range: 7 | 30): Promise<void> {
  const request = ++latest;
  error = null;
  const offset = offsetMinutes();
  try {
    const reply = await transport.call({
      method: "stats.week",
      params: { project: id, days: range, offset_min: offset },
    });
    if (request !== latest) return;
    today = dayOf(Date.now(), offset);
    week = reply.data;
  } catch (err) {
    if (request === latest) error = err instanceof Error ? err.message : String(err);
  }
}

$effect(() => {
  const id = project?.id;
  const range = days;
  untrack(() => {
    if (id) void read(id, range);
  });
});

// "Look back with an agent" from the palette opened this page to start it.
$effect(() => {
  const id = project?.id;
  if (id && look && takeLookBackAsk(id)) untrack(() => void look.start());
});

function open(path: string): void {
  workspace.openFile(path);
  showCode(workspace);
}

async function addAllow(suggestion: Parameters<NonNullable<typeof look>["addAllow"]>[0]): Promise<void> {
  if (await look?.addAllow(suggestion)) announce(`Always allowed: ${suggestion.rule.match ?? suggestion.command}`);
}

async function addRule(rule: Parameters<NonNullable<typeof look>["addRule"]>[0]): Promise<void> {
  if (await look?.addRule(rule)) announce("Added to AGENTS.md");
}

const shade = (cell: Cell | null) => (cell ? `l${cell.level}` : "out");
</script>

<ViewFrame testid="week">
  {#snippet tools()}
    <div class="chips" role="radiogroup" aria-label="Range">
      {#each [[7, "Week"], [30, "Month"]] as const as [value, label] (value)}
        <button
          type="button"
          role="radio"
          class="btn quiet sm"
          aria-checked={days === value}
          data-testid="week-range-{value}"
          onclick={() => (days = value)}>{label}</button
        >
      {/each}
    </div>
  {/snippet}
  <div class="page">
    {#if error}<p class="error" role="alert">The week could not be read: {error}</p>{/if}
    {#if week}
      {#if !week.no_git}
        <p class="headline" data-testid="week-git">
          {gitLine(week)}{#if linesLine(week)}<span class="lines">{linesLine(week)}</span>{/if}
        </p>
      {/if}
      <dl class="numbers">
        <div><dt>Kept</dt><dd data-testid="week-kept">{week.kept}</dd></div>
        <div><dt>Discarded</dt><dd data-testid="week-discarded">{week.discarded}</dd></div>
        <div><dt>Streak</dt><dd data-testid="week-streak">{count(week.streak, "day")}</dd></div>
      </dl>
      <div
        class="heat"
        role="img"
        aria-label={`Last 12 weeks: ${count(workDays, "day")} with work`}
        data-testid="week-heat"
      >
        {#each weeks as column, i (i)}
          <div class="column">
            {#each column as cell, j (j)}
              <span class="cell {shade(cell)}" title={cell ? cellTitle(cell) : undefined}></span>
            {/each}
          </div>
        {/each}
      </div>
      {#if week.most_changed.length}
        <h3>Changed most</h3>
        <ul class="files" data-testid="week-files">
          {#each week.most_changed as file (file.path)}
            <li>
              <button type="button" class="file" onclick={() => open(file.path)}>
                <span class="path" title={file.path}>{file.path}</span>
                <span class="times">{file.commits}×</span>
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}

    {#if look}
      <section class="look" aria-labelledby="look-title" data-testid="look-back">
        <div class="look-head">
          <h3 id="look-title">Look back with an agent</h3>
          {#if look.phase === "working"}
            <button type="button" class="btn quiet sm" data-testid="look-stop" onclick={() => look.stop()}>Stop</button>
          {:else}
            <button type="button" class="btn sm" data-testid="look-start" onclick={() => void look.start()}
              >{look.phase === "done" ? "Look again" : "Look back"}</button
            >
          {/if}
        </div>
        {#if look.phase === "working"}
          <p class="muted" role="status">Looking back…</p>
        {/if}
        {#if look.error}<p class="error" role="alert">{look.error}</p>{/if}
        {#if look.allow.length || look.rules.length}
          <ul class="suggestions">
            {#each look.allow as suggestion (suggestion.command)}
              <li data-testid="look-allow">
                <p class="said">You allowed <code>{suggestion.command}</code> {count(suggestion.times, "time")}</p>
                <div class="actions">
                  <button
                    type="button"
                    class="btn sm"
                    disabled={look.adding !== null}
                    aria-busy={look.adding === suggestion.command}
                    onclick={() => void addAllow(suggestion)}>Always allow</button
                  >
                  <button type="button" class="btn quiet sm" onclick={() => look.skipAllow(suggestion)}>Skip</button>
                </div>
              </li>
            {/each}
            {#each look.rules as rule (rule.text)}
              <li data-testid="look-rule">
                {#if rule.why}<p class="said">{rule.why}</p>{/if}
                <p class="line"><span class="where">AGENTS.md</span> {rule.text}</p>
                <div class="actions">
                  <button
                    type="button"
                    class="btn sm"
                    disabled={look.adding !== null}
                    aria-busy={look.adding === rule.text}
                    onclick={() => void addRule(rule)}>Add to AGENTS.md</button
                  >
                  <button type="button" class="btn quiet sm" onclick={() => look.skipRule(rule)}>Skip</button>
                </div>
              </li>
            {/each}
          </ul>
        {:else if look.phase === "done" && !look.error}
          <p class="muted" data-testid="look-nothing">Nothing to suggest from the last two weeks.</p>
        {/if}
      </section>
    {/if}
  </div>
</ViewFrame>

<style>
  .page {
    display: flex;
    flex-direction: column;
    gap: var(--gap-group);
    width: 100%;
    max-width: var(--read-w);
    padding: var(--sp-1) var(--pad-panel) var(--sp-6);
  }
  .chips {
    display: flex;
    gap: var(--sp-1);
  }
  .chips > :global(:is(.btn, #kit)[aria-checked="true"]) {
    background: var(--sel);
    color: var(--text);
  }
  .headline {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-1) var(--sp-3);
    align-items: baseline;
    margin: 0;
    font: var(--t-title2);
  }
  .lines,
  .muted,
  .said,
  .times,
  dt {
    color: var(--text-2);
    font: var(--t-small);
  }
  .numbers {
    display: flex;
    gap: var(--sp-8);
    margin: 0;
  }
  dd {
    margin: 0;
    font: var(--t-title2);
  }
  .heat {
    display: flex;
    gap: var(--sp-1);
  }
  .column {
    display: grid;
    grid-template-rows: repeat(7, 12px);
    gap: var(--sp-1);
  }
  .cell {
    width: 12px;
    border-radius: 3px;
  }
  .l0 {
    background: var(--s3);
  }
  .l1 {
    background: color-mix(in srgb, var(--accent) 35%, var(--s3));
  }
  .l2 {
    background: color-mix(in srgb, var(--accent) 65%, var(--s3));
  }
  .l3 {
    background: var(--accent);
  }
  h3 {
    margin: 0;
    color: var(--text-2);
    font: var(--t-caption);
  }
  .files,
  .suggestions {
    display: flex;
    flex-direction: column;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .files {
    margin: calc(-1 * var(--gap-group) + var(--sp-1)) calc(-1 * var(--sp-2)) 0;
  }
  .file {
    display: flex;
    gap: var(--sp-3);
    align-items: baseline;
    justify-content: space-between;
    width: 100%;
    padding: var(--sp-1) var(--sp-2);
    color: var(--text);
    font: var(--t-small);
    text-align: left;
    background: none;
    border: 0;
    border-radius: var(--r-sm);
  }
  .file:hover {
    background: var(--s2);
  }
  .path {
    overflow: hidden;
    font-family: var(--mono);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .look {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding-top: var(--sp-4);
    border-top: 1px solid var(--separator);
  }
  .look-head {
    display: flex;
    gap: var(--gap-ctl);
    align-items: center;
    justify-content: space-between;
  }
  .look-head h3 {
    color: var(--text);
    font: var(--t-headline);
  }
  .suggestions {
    gap: var(--sp-3);
  }
  .suggestions li {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
  }
  .said,
  .line,
  .muted {
    margin: 0;
  }
  .line {
    font: var(--t-body);
  }
  .where {
    margin-right: var(--sp-1);
    color: var(--text-3);
    font: var(--t-caption);
  }
  .actions {
    display: flex;
    gap: var(--btn-gap);
  }
  button[aria-busy="true"] {
    cursor: progress;
  }
  .error {
    margin: 0;
    color: var(--danger);
    font: var(--t-small);
  }
</style>
