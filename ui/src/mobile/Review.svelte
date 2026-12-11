<script lang="ts">
// What a task did, opened from Needs you: its summary, the files it changed,
// Keep or Discard (each with its Undo), and Ask for changes in its
// conversation (ADR 0014, amendment 2026-12-07).
import { sessionSummary } from "../agents/summary";
import TaskSummary from "../agents/TaskSummary.svelte";
import Header from "./Header.svelte";
import Mark from "./Mark.svelte";
import type { Phone } from "./phone.svelte";
import { href } from "./route";
import Screen from "./Screen.svelte";
import { changes, taskOf } from "./tasks";

let { phone, session: id }: { phone: Phone; session: string } = $props();

const task = $derived(taskOf(phone, id));
const project = $derived(task?.project ? phone.project(task.project) : undefined);
const messages = $derived(phone.transcripts.get(id));
const summary = $derived(
  task ? sessionSummary(task.reviews.find((r) => r.session === id) ?? task.reviews[0], messages) : null,
);
const files = $derived(task?.reviews.flatMap((r) => r.files) ?? []);
const undoable = $derived(
  task?.word === "kept"
    ? phone.reviews.filter((r) => task.sessions.includes(r.session) && r.state === "approved" && r.can_undo_keep)
    : [],
);
const undiscardable = $derived(
  task?.word === "discarded"
    ? phone.reviews.filter((r) => task.sessions.includes(r.session) && r.state === "rejected" && r.can_undo)
    : [],
);
let deciding = $state(false);

$effect(() => {
  if (phone.status === "open" && !phone.transcripts.has(id)) void phone.loadTranscript(id);
});

async function decide(work: () => Promise<boolean>): Promise<void> {
  if (deciding) return;
  deciding = true;
  await work();
  deciding = false;
}
</script>

{#snippet top()}
  <Header title={task?.title ?? "Review"} status={phone.status} retry={() => phone.retry()} back={href({ screen: "home" })}>
    {#snippet backLabel()}Needs you{/snippet}
    {#snippet sub()}
      {#if project}<Mark projects={phone.projects} id={project.id} />{project.name}{" · "}{/if}
      {#if task}{changes(task.reviews)}{/if}
    {/snippet}
  </Header>
{/snippet}

{#snippet foot()}
  {#if task?.word === "ready-for-review"}
    <div class="actions">
      <button type="button" class="btn" aria-disabled={deciding} onclick={() => void decide(() => phone.discard(task.reviews))}
        >Discard</button
      >
      <button type="button" class="btn primary" aria-disabled={deciding} onclick={() => void decide(() => phone.keep(task.reviews))}
        >Keep</button
      >
    </div>
    <a class="btn quiet sm ask" href={href({ screen: "task", session: id })}>Ask for changes</a>
  {:else if undiscardable.length > 0}
    <p class="kept" role="status">
      Discarded.
      <button
        type="button"
        class="btn quiet sm"
        aria-disabled={deciding}
        onclick={() => void decide(() => phone.undoDiscard(undiscardable))}>Undo</button
      >
    </p>
  {:else if undoable.length > 0}
    <p class="kept" role="status">
      Kept in the project.
      <button type="button" class="btn quiet sm" aria-disabled={deciding} onclick={() => void decide(() => phone.undoKeep(undoable))}
        >Undo</button
      >
    </p>
  {/if}
{/snippet}

<Screen {top} foot={task?.word === "ready-for-review" || undoable.length > 0 || undiscardable.length > 0 ? foot : undefined}>
  {#if task}
    {#if summary}
      <section class="card" aria-label="What it did"><TaskSummary {summary} /></section>
    {:else if task.reviews[0]?.summary}
      <p class="card">{task.reviews[0].summary}</p>
    {/if}
    {#if files.length > 0}
      <section class="group" aria-labelledby="files-title">
        <h2 class="group-title" id="files-title">Files</h2>
        <ul class="island" data-testid="files">
          {#each files as file (file.path)}
            <li>
              <span class="path">{file.path}</span>
              <span class="count"><span class="add">+{file.additions}</span> <span class="del">−{file.deletions}</span></span>
            </li>
          {/each}
        </ul>
      </section>
    {/if}
  {:else if phone.loaded}
    <p role="status">This task is not on your computer any more.</p>
  {/if}
</Screen>

<style>
  p.card {
    margin: 0;
  }
  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-3);
    min-height: 44px;
    padding: var(--sp-2) var(--sp-4);
  }
  .path {
    min-width: 0;
    font: 400 0.875rem / 1.25rem var(--mono);
    overflow-wrap: anywhere;
  }
  .count {
    flex: none;
    font: var(--t-small);
    font-variant-numeric: tabular-nums;
  }
  .add {
    color: var(--ok);
  }
  .del {
    color: var(--danger);
  }
  .actions {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--sp-3);
  }
  .ask {
    display: flex;
    width: fit-content;
    margin: var(--sp-2) auto 0;
  }
  .kept {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-2);
    margin: 0;
    color: var(--text-2);
  }
</style>
