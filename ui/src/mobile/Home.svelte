<script lang="ts">
// Tasks: every task on the computer, in the board's three columns, each with
// one of the board's words and one short line. "Needs you" carries the same
// count as the computer. Tasks start on the computer.

import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD, WORD_GLYPH } from "../kit/status";
import { waitingTasks } from "../needs/queue";
import Icon from "../shell/Icon.svelte";
import Header from "./Header.svelte";
import type { Phone } from "./phone.svelte";
import { href } from "./route";
import { groupTasks, type PhoneTask, phoneNeeds, phoneTasks } from "./tasks";

let { phone }: { phone: Phone } = $props();

const all = $derived(phoneTasks(phone));
const groups = $derived(groupTasks(all));
const count = $derived(waitingTasks(phoneNeeds(phone)));
const sections = $derived(
  [
    { id: "needs-you", title: "Needs you", count, rows: groups.needs },
    { id: "working", title: "Working", count: groups.working.length, rows: groups.working },
    { id: "finished", title: "Finished", count: groups.finished.length, rows: groups.finished },
  ].filter((s) => s.rows.length > 0),
);
</script>

{#snippet computer()}
  <a class="btn icon" href={href({ screen: "computer" })} aria-label="Computer"><Icon name="monitor" /></a>
{/snippet}

<Header title="Tasks" status={phone.status} back={false} end={computer} />

{#if phone.error}<p class="error" role="alert">{phone.error}</p>{/if}

{#if phone.loaded && all.length === 0}
  <p class="empty">No tasks yet. Start one on your computer.</p>
{/if}

{#each sections as section (section.id)}
  <section aria-labelledby="group-{section.id}">
    <h2 class="group-title" id="group-{section.id}">{section.title} · {section.count}</h2>
    <ul class="island" data-testid={section.id}>
      {#each section.rows as task (task.lead)}
        {@render row(task)}
      {/each}
    </ul>
  </section>
{/each}

<!-- A command or a path in mono, so `ls` never reads as "Is". -->
{#snippet note(task: PhoneTask)}
  <!-- After the verb's space: a file named "it" must not match inside "Edit". -->
  {@const at = task.code ? task.note.indexOf(` ${task.code}`) + 1 : 0}
  {#if at > 0}{task.note.slice(0, at)}<code>{task.code}</code>{task.note.slice(at + task.code.length)}{:else}{task.note}{/if}
{/snippet}

{#snippet row(task: PhoneTask)}
  <li>
    <a class="row" href={href({ screen: "task", session: task.lead })}>
      <StatusGlyph {...WORD_GLYPH[task.word]} />
      <span class="text">
        <span class="title">{task.title}</span>
        <span class="note">{WORD[task.word]}{#if task.note}{" · "}{@render note(task)}{/if}</span>
      </span>
      {#if task.steps}<span class="steps"
          ><span aria-hidden="true">{task.steps}</span><span class="visually-hidden"
            >, {task.steps.replace("/", " of ")} steps done</span
          ></span
        >{/if}
    </a>
  </li>
{/snippet}

<style>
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
  .title {
    font-weight: 600;
  }
  .note {
    font: var(--t-small);
    color: var(--text-2);
  }
  .note code {
    font-family: var(--mono);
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
