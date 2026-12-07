<script lang="ts">
// The project's Schedules pane (ADR 0017): its schedules, each with when it
// runs next and how the last run went, and a form that adds or changes one.
// Shown only while scheduled tasks are on (Settings > Agents).
import { tick, untrack } from "svelte";
import { providers } from "../agents/providers.svelte";
import { MODE_WORDS } from "../agents/task-mode";
import type { AgentKind, Schedule, ScheduleDraft, ScheduleKind } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { useOvra } from "../shell/context";
import EmptyState from "../shell/EmptyState.svelte";
import { schedules } from "./schedules.svelte";
import { MORNING_SUMMARY, type Template } from "./templates";
import { DAYS, eventText, lastText, localZone, momentText, whenText } from "./words";

const { transport, workspace } = useOvra();
const store = schedules(transport);
const names = providers(transport);

const project = $derived(workspace.project?.id ?? null);
const list = $derived(project ? store.list(project) : []);
const agents = $derived(names.startable);
/** Offered until the project has a schedule of that name. */
const morning = $derived(!list.some((s) => s.name === MORNING_SUMMARY.name));

/** `runs`: at days and a time, or when a GitHub event happens (ADR 0017). */
type Form = {
  name: string;
  prompt: string;
  kind: ScheduleKind;
  agent: AgentKind;
  days: number[];
  time: string;
  runs: "time" | "checks_failed" | "issue_labeled";
  label: string;
  /** Runs start at Bypass instead of the project's level held at Auto; times only. */
  bypass: boolean;
};
const blank = (): Form => ({
  name: "",
  prompt: "",
  kind: "research",
  agent: "claude",
  days: [1, 2, 3, 4, 5, 6, 7],
  time: "09:00",
  runs: "time",
  label: "",
  bypass: false,
});

let form = $state<Form>(blank());
/** Anyone may write an issue, so a label only starts research. */
const researchOnly = $derived(form.runs === "issue_labeled");
/** The schedule being changed, or null for a new one; the form shows while `open`. */
let editing = $state<Schedule | null>(null);
let open = $state(false);
let saving = $state(false);
let error = $state<string | null>(null);
/** A row's last error (Run now, Pause, Remove), by schedule. */
let rowError = $state<Record<string, string>>({});
let now = $state(Date.now());
let pane = $state<HTMLElement>();

$effect(() => {
  const id = project;
  if (!id) return;
  untrack(() => void store.load(id).catch(() => undefined));
});

$effect(() => {
  if (researchOnly && form.kind !== "research") form.kind = "research";
});

$effect(() => {
  const timer = setInterval(() => (now = Date.now()), 60_000);
  return () => clearInterval(timer);
});

function text(err: unknown): string {
  if (err instanceof CoreError) return err.error.message;
  return err instanceof Error ? err.message : String(err);
}

async function show(schedule: Schedule | null, template?: Template): Promise<void> {
  editing = schedule;
  error = null;
  form = schedule
    ? {
        ...blank(),
        name: schedule.name,
        prompt: schedule.prompt,
        kind: schedule.kind,
        agent: schedule.agent,
        ...(schedule.when ? { days: [...schedule.when.days], time: schedule.when.time } : {}),
        runs: schedule.on?.event ?? "time",
        label: schedule.on?.event === "issue_labeled" ? schedule.on.label : "",
        bypass: !!schedule.bypass,
      }
    : template
      ? { ...blank(), ...template, days: [...template.days] }
      : blank();
  open = true;
  await tick();
  pane?.querySelector<HTMLElement>("[data-field=name]")?.focus();
}

function toggleDay(day: number): void {
  form.days = form.days.includes(day) ? form.days.filter((d) => d !== day) : [...form.days, day].sort();
}

async function save(event: SubmitEvent): Promise<void> {
  event.preventDefault();
  if (!project || saving) return;
  saving = true;
  error = null;
  try {
    const base = { name: form.name, prompt: form.prompt, kind: form.kind, agent: form.agent };
    const draft: ScheduleDraft =
      form.runs === "time"
        ? {
            ...base,
            when: { days: form.days, time: form.time, time_zone: localZone() },
            ...(form.bypass && form.kind === "own_copy" ? { bypass: true } : {}),
          }
        : form.runs === "checks_failed"
          ? { ...base, when: null, on: { event: "checks_failed" } }
          : { ...base, kind: "research", when: null, on: { event: "issue_labeled", label: form.label } };
    await store.save(project, draft, editing?.id);
    open = false;
    editing = null;
  } catch (err) {
    error = text(err);
  } finally {
    saving = false;
  }
}

async function act(schedule: Schedule, run: () => Promise<unknown>): Promise<void> {
  const { [schedule.id]: _, ...rest } = rowError;
  rowError = rest;
  try {
    await run();
  } catch (err) {
    rowError = { ...rowError, [schedule.id]: text(err) };
  }
}
</script>

<div class="schedules" data-testid="schedules-pane" bind:this={pane}>
  {#if list.length === 0 && !open}
    <div class="empty">
      <EmptyState
        headline="No schedules"
        line="A schedule starts an agent at the days and time you choose, for example to look for bugs every night."
        actions={[
          { label: "Add schedule", run: () => void show(null) },
          { label: "Add morning summary", run: () => void show(null, MORNING_SUMMARY) },
        ]}
        testid="schedules-empty"
      />
    </div>
  {:else}
    <ul aria-label="Schedules">
      {#each list as schedule (schedule.id)}
        <li data-testid="schedule-row">
          <div class="head">
            <strong>{schedule.name}</strong>
            <span class="muted">{schedule.on ? eventText(schedule.on) : schedule.when ? whenText(schedule.when) : ""}</span>
            <span class="muted">{MODE_WORDS[schedule.kind === "research" ? "research" : "own"].label}</span>
          </div>
          {#if schedule.paused || !schedule.on}
            <p class="muted" data-testid="schedule-next">
              {schedule.paused ? "Paused" : schedule.next_ms ? `Next run ${momentText(schedule.next_ms, now)}` : "Not scheduled"}
            </p>
          {/if}
          {#if schedule.last}
            <p class="muted" data-testid="schedule-last">{lastText(schedule.last, now)}</p>
          {/if}
          {#if rowError[schedule.id]}<p class="error" role="alert">{rowError[schedule.id]}</p>{/if}
          <p class="actions-row">
            {#if !schedule.on}
              <button class="btn sm" type="button" onclick={() => void act(schedule, () => store.runNow(schedule.id))}
                >Run now</button
              >
            {/if}
            <button class="btn sm" type="button" onclick={() => void act(schedule, () => store.setPaused(schedule.id, !schedule.paused))}
              >{schedule.paused ? "Resume" : "Pause"}</button
            >
            <button class="btn sm" type="button" onclick={() => void show(schedule)}>Edit</button>
            <button
              class="btn danger sm"
              type="button"
              aria-label={`Remove ${schedule.name}`}
              onclick={() => void act(schedule, () => store.remove(schedule))}>Remove</button
            >
          </p>
        </li>
      {/each}
    </ul>
    {#if !open}
      <p class="actions-row">
        <button class="btn" type="button" data-testid="schedules-add" onclick={() => void show(null)}>Add schedule…</button>
        {#if morning}
          <button class="btn quiet" type="button" data-testid="schedules-add-morning" onclick={() => void show(null, MORNING_SUMMARY)}
            >Add morning summary…</button
          >
        {/if}
      </p>
    {/if}
  {/if}

  {#if open}
    <form onsubmit={save} aria-label={editing ? `Change ${editing.name}` : "New schedule"} data-testid="schedule-form">
      <label>
        Name
        <input bind:value={form.name} data-field="name" placeholder="For example Nightly bugs" autocomplete="off" />
      </label>
      <label>
        What to do
        <textarea bind:value={form.prompt} rows="3" placeholder="For example Look for bugs in the code changed yesterday"
        ></textarea>
      </label>
      <fieldset>
        <legend>Starts</legend>
        <label class="choice">
          <input type="radio" name="schedule-runs" value="time" bind:group={form.runs} />
          At set times
        </label>
        <label class="choice">
          <input type="radio" name="schedule-runs" value="checks_failed" bind:group={form.runs} />
          When a check fails on my pull requests
        </label>
        <label class="choice">
          <input type="radio" name="schedule-runs" value="issue_labeled" bind:group={form.runs} />
          When an issue gets a label
        </label>
        {#if form.runs !== "time"}
          <p class="muted" data-testid="schedule-event-hint">
            Ovra looks at GitHub with your gh every 5 minutes. What it reads goes to the agent as untrusted text.
          </p>
        {/if}
      </fieldset>
      {#if form.runs === "issue_labeled"}
        <label>
          Label
          <input bind:value={form.label} data-field="label" required placeholder="For example needs-triage" autocomplete="off" />
        </label>
      {/if}
      <fieldset>
        <legend>Kind</legend>
        <label class="choice">
          <input type="radio" name="schedule-kind" value="research" bind:group={form.kind} />
          {MODE_WORDS.research.label} <span class="muted">{MODE_WORDS.research.more}</span>
        </label>
        <label class="choice" class:off={researchOnly}>
          <input type="radio" name="schedule-kind" value="own_copy" bind:group={form.kind} disabled={researchOnly} />
          {MODE_WORDS.own.label}
          <span class="muted">{researchOnly ? "Not for issues: anyone can write one." : MODE_WORDS.own.more}</span>
        </label>
      </fieldset>
      {#if agents.length > 1}
        <label>
          Agent
          <select bind:value={form.agent}>
            {#each agents as agent (agent)}<option value={agent}>{names.name(agent)}</option>{/each}
          </select>
        </label>
      {/if}
      {#if form.runs === "time"}
      <fieldset>
        <legend>Days</legend>
        <div class="days">
          {#each DAYS as day, at (day)}
            <label class="day">
              <input type="checkbox" checked={form.days.includes(at + 1)} onchange={() => toggleDay(at + 1)} />
              {day}
            </label>
          {/each}
        </div>
      </fieldset>
      <label>
        Time
        <input type="time" bind:value={form.time} required data-field="time" />
      </label>
      {#if form.kind === "own_copy"}
        <label class="choice" title="Off: runs start at the project's level, at most Auto, as nobody watches them start.">
          <input type="checkbox" bind:checked={form.bypass} data-testid="schedule-bypass" />
          Run at Bypass <span class="muted">Nothing asks, even about keys and pushes.</span>
        </label>
      {/if}
      {/if}
      {#if error}<p class="error" role="alert" data-testid="schedule-error">{error}</p>{/if}
      <p class="actions-row">
        <button type="submit" class="btn primary" aria-busy={saving}>{editing ? "Save" : "Add schedule"}</button>
        <button class="btn quiet" type="button" onclick={() => ((open = false), (editing = null), (error = null))}>Cancel</button>
      </p>
    </form>
  {/if}
</div>

<style>
  .schedules {
    max-width: 560px;
  }
  .muted,
  label,
  legend {
    color: var(--text-2);
    font: var(--t-small);
  }
  .empty > :global(.empty) {
    padding: 0 0 var(--sp-2);
  }
  ul {
    list-style: none;
    display: grid;
    gap: var(--sp-1);
    margin: 0 0 var(--sp-2);
    padding: 0;
  }
  li {
    display: grid;
    gap: 2px;
    padding: var(--sp-2) var(--sp-3);
    background: var(--s1);
    border-radius: var(--r-md);
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: var(--sp-2);
  }
  p {
    margin: 0;
  }
  .actions-row {
    display: flex;
    flex-wrap: wrap;
    gap: var(--btn-gap);
    margin-top: var(--sp-1);
  }
  form {
    display: grid;
    gap: var(--sp-2);
    margin-top: var(--sp-2);
  }
  form > label {
    display: grid;
    gap: var(--sp-1);
  }
  fieldset {
    margin: 0;
    padding: 0;
    border: 0;
    display: grid;
    gap: var(--sp-1);
  }
  .choice,
  .day {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    color: var(--text);
  }
  .choice .muted {
    margin-left: var(--sp-1);
  }
  .choice.off {
    color: var(--text-2);
  }
  .days {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-2);
  }
  input:not([type="checkbox"], [type="radio"]),
  select,
  textarea {
    font: inherit;
    padding: var(--sp-1) var(--sp-3);
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--r-md);
  }
  textarea {
    resize: vertical;
  }
  .error {
    color: var(--danger);
  }
</style>
