<script lang="ts">
// Tasks: every task on the computer, one sheet per project with its mark,
// what needs the person first, each with one of the board's words and one
// short line. Chips narrow the list; New task goes to the Coordinator.
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD, WORD_GLYPH } from "../kit/status";
import Icon from "../shell/Icon.svelte";
import Header from "./Header.svelte";
import Mark from "./Mark.svelte";
import type { Phone } from "./phone.svelte";
import { href } from "./route";
import Screen from "./Screen.svelte";
import TaskNote from "./TaskNote.svelte";
import { groupTasks, type PhoneTask, phoneTasks } from "./tasks";

let { phone }: { phone: Phone } = $props();

type Filter = "all" | "waiting" | "working" | "ready";
const FILTERS: { id: Filter; label: string; keep: (t: PhoneTask) => boolean }[] = [
  { id: "all", label: "All", keep: () => true },
  { id: "waiting", label: "Waiting", keep: (t) => !!t.needs && t.needs !== "review" },
  { id: "working", label: "Working", keep: (t) => !t.needs && (t.word === "working" || t.word === "queued") },
  { id: "ready", label: "Ready", keep: (t) => t.word === "ready-for-review" },
];
let filter = $state<Filter>("all");

/** What needs the person first, then what works, then the rest. */
const all = $derived.by(() => {
  const groups = groupTasks(phoneTasks(phone));
  return [...groups.needs, ...groups.working, ...groups.finished];
});
const chips = $derived(
  FILTERS.map((f) => ({ ...f, count: all.filter(f.keep).length })).filter((f) => f.id === "all" || f.count > 0),
);
const shown = $derived(all.filter(FILTERS.find((f) => f.id === filter)?.keep ?? (() => true)));
const byProject = $derived(
  phone.projects
    .map((project) => ({ project, rows: shown.filter((t) => t.project === project.id) }))
    .filter((p) => p.rows.length > 0),
);
</script>

{#snippet newTask()}
  <!-- Icon alone: with it named, "Tasks" was cut to "Tas…" on an iPhone. -->
  <a class="btn icon" href={href({ screen: "coordinator" })} aria-label="New task" title="New task"><Icon name="plus" /></a>
{/snippet}

{#snippet top()}
  <Header title="Tasks" status={phone.status} end={newTask} />
  {#if all.length > 0}
    <div class="chips" role="group" aria-label="Show">
      {#each chips as chip (chip.id)}
        <button type="button" class="chip" aria-pressed={filter === chip.id} onclick={() => (filter = chip.id)}
          >{chip.label} <span class="count">{chip.count}</span></button
        >
      {/each}
    </div>
  {/if}
{/snippet}

<Screen {top}>
  {#if phone.error}<p class="error" role="alert">{phone.error}</p>{/if}

  {#if phone.loaded && all.length === 0}
    <p class="empty">No tasks yet. <a href={href({ screen: "coordinator" })}>Tell the Coordinator</a> what to do.</p>
  {/if}

  {#each byProject as { project, rows } (project.id)}
    <section class="island" aria-labelledby="project-{project.id}" data-testid="project">
      <div class="project">
        <Mark projects={phone.projects} id={project.id} big />
        <span class="name">
          <span class="title" id="project-{project.id}">{project.name}</span>
          {#if project.parent}<span class="note">{project.parent}</span>{/if}
        </span>
        <a
          class="btn icon quiet"
          href={href({ screen: "coordinator", project: project.id })}
          aria-label="Coordinator of {project.name}"
          title="Coordinator"><Icon name="agent" /></a
        >
      </div>
      <ul>
        {#each rows as task (task.lead)}
          <li>
            <a class="row" href={href({ screen: "task", session: task.lead })} data-needs={task.needs ?? undefined}>
              <StatusGlyph {...WORD_GLYPH[task.word]} />
              <span class="text">
                <span class="title">{task.title}</span>
                <span class="note">{WORD[task.word]}{#if task.note}{" · "}<TaskNote {task} />{/if}</span>
              </span>
              {#if task.steps}<span class="steps"
                  ><span aria-hidden="true">{task.steps}</span><span class="visually-hidden"
                    >, {task.steps.replace("/", " of ")} steps done</span
                  ></span
                >{/if}
            </a>
          </li>
        {/each}
      </ul>
    </section>
  {/each}
</Screen>

<style>
  .chips {
    display: flex;
    gap: var(--sp-2);
    overflow-x: auto;
    padding-top: var(--sp-2);
    scrollbar-width: none;
  }
  .chip {
    flex: none;
    min-height: 2.25rem;
    padding: 0 var(--sp-3);
    border-radius: 999px;
    border: 1px solid var(--separator);
    background: var(--s1);
    color: var(--text);
    font: 500 0.875rem / 1.25rem var(--font);
  }
  .chip[aria-pressed="true"] {
    background: var(--text);
    border-color: var(--text);
    color: var(--s0);
  }
  .count {
    opacity: 0.7;
    font-variant-numeric: tabular-nums;
  }
  .project {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    padding: var(--sp-3) var(--sp-2) var(--sp-3) var(--sp-4);
  }
  .name {
    display: grid;
    flex: 1;
    min-width: 0;
  }
  .name .title {
    font: 600 1.0625rem / 1.375rem var(--font);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li + li {
    border-top: 1px solid var(--separator);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    min-height: 60px;
    padding: var(--sp-2) var(--sp-4);
    color: var(--text);
    text-decoration: none;
  }
  .row:active {
    background: var(--s3);
  }
  .text {
    display: grid;
    flex: 1;
    min-width: 0;
  }
  .steps {
    flex: none;
    font: var(--t-small);
    color: var(--text-2);
    font-variant-numeric: tabular-nums;
  }
  .title,
  .note {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row .title {
    font-weight: 500;
  }
  .note {
    font: var(--t-small);
    color: var(--text-2);
  }
  .empty {
    color: var(--text-2);
    text-align: center;
    padding-top: 20vh;
  }
  .error {
    color: var(--danger);
  }
</style>
