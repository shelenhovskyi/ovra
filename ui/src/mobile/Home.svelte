<script lang="ts">
// Needs you: what waits for the person, one card per thing, answered right
// here (Allow, an option, Keep); its title opens it in full. Above them, what
// turned ready while the phone was away. Everything else is under Tasks.
import { waitingTasks } from "../needs/queue";
import ApprovalCard from "./ApprovalCard.svelte";
import { type Seen, sinceLeft } from "./away";
import CardHead from "./CardHead.svelte";
import Header from "./Header.svelte";
import type { Phone } from "./phone.svelte";
import QuestionCard from "./QuestionCard.svelte";
import { href } from "./route";
import Screen from "./Screen.svelte";
import { changes, groupTasks, phoneNeeds, phoneTasks } from "./tasks";

let { phone, seen }: { phone: Phone; seen: Seen | null } = $props();

const all = $derived(phoneTasks(phone));
const waiting = $derived(groupTasks(all).needs);
const count = $derived(waitingTasks(phoneNeeds(phone)));
const projects = $derived(new Set(waiting.map((t) => t.project)).size);
const away = $derived(sinceLeft(seen, all, Date.now()));
let keeping = $state(false);

async function keep(items: Parameters<Phone["keep"]>[0]): Promise<void> {
  if (keeping) return;
  keeping = true;
  await phone.keep(items);
  keeping = false;
}
</script>

{#snippet top()}
  <Header title="Needs you" status={phone.status} retry={() => phone.retry()}>
    {#snippet sub()}{count} waiting{projects > 1 ? ` · ${projects} projects` : ""}{/snippet}
  </Header>
{/snippet}

<Screen {top}>
  {#if phone.error}<p class="error" role="alert">{phone.error}</p>{/if}
  {#if away}<a class="away" href={href({ screen: "tasks" })} data-testid="since-left">{away}</a>{/if}

  {#if phone.loaded && waiting.length === 0}
    <p class="empty">Nothing waits for you. <a href={href({ screen: "tasks" })}>See tasks</a></p>
  {/if}

  {#each waiting as task (task.lead)}
    {#if task.needs === "approval"}
      {#each task.asking as request (request.id)}
        <ApprovalCard {phone} {request} brief={href({ screen: "ask", request: request.id })}>
          {#snippet head()}<CardHead {phone} {task} kind="Permission" />{/snippet}
        </ApprovalCard>
      {/each}
    {:else if task.needs === "question" && task.task}
      {@const board = task.task.id}
      {#each task.questions as entry (entry.id)}
        <QuestionCard {phone} task={board} {entry}>
          {#snippet head()}<CardHead {phone} {task} kind="Question" />{/snippet}
        </QuestionCard>
      {/each}
    {:else if task.needs === "review"}
      <article class="card" data-testid="ready" aria-labelledby="ready-{task.lead}">
        <CardHead {phone} {task} kind="Ready for review" tone="ready" />
        <h2 id="ready-{task.lead}"><a href={href({ screen: "review", session: task.lead })}>{changes(task.reviews)}</a></h2>
        <div class="actions">
          <a class="btn" href={href({ screen: "review", session: task.lead })}>Review</a>
          <button type="button" class="btn primary" aria-disabled={keeping} onclick={() => void keep(task.reviews)}>Keep</button>
        </div>
      </article>
    {:else}
      <article class="card" aria-labelledby="failed-{task.lead}">
        <CardHead {phone} {task} kind="Failed" tone="failed" />
        <h2 id="failed-{task.lead}"><a href={href({ screen: "task", session: task.lead })}>{task.note || "It stopped with an error"}</a></h2>
      </article>
    {/if}
  {/each}
</Screen>

<style>
  .away {
    display: block;
    padding: var(--sp-3) var(--sp-4);
    border: 1px dashed var(--separator);
    border-radius: var(--r-lg);
    color: var(--text-2);
    font: var(--t-small);
    text-decoration: none;
  }
  h2 {
    margin: 0;
    font: 600 1.0625rem / 1.375rem var(--font);
    overflow-wrap: anywhere;
  }
  h2 a {
    color: inherit;
    text-decoration: none;
  }
  .actions {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--sp-3);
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
