<script lang="ts">
// Tasks: every task on the computer, grouped as on the desktop's Tasks home,
// each with one status and one short line. Tasks start on the computer.

import StatusGlyph from "../kit/StatusGlyph.svelte";
import Icon from "../shell/Icon.svelte";
import Header from "./Header.svelte";
import type { Phone } from "./phone.svelte";
import { href } from "./route";
import { groupTasks, type PhoneTask, phoneTasks } from "./tasks";

let { phone }: { phone: Phone } = $props();

const all = $derived(phoneTasks(phone));
const groups = $derived(groupTasks(all));
const sections = $derived(
  [
    { id: "needs-you", title: "Needs you", rows: groups.needs },
    { id: "working", title: "Working", rows: groups.working },
    { id: "ready", title: "Ready for review", rows: groups.ready },
    { id: "done", title: "Done", rows: groups.done },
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
    <h2 class="group-title" id="group-{section.id}">{section.title}</h2>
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
      <StatusGlyph kind={task.kind} still={task.still} />
      <span class="text">
        <span class="title">{task.title}</span>
        <span class="note">{@render note(task)}</span>
      </span>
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
    min-width: 0;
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
