<script lang="ts">
// What was answered on the task's board lately, so a slip can be changed from
// the phone too: a question Ovra answered with its recommendation after 30
// minutes (for a day), and the person's own answers (for an hour). Change
// opens the other options; picking one leaves the note the desktop and the
// agents read as the new answer (docs/specs/deferred-questions.md).
import { SvelteSet } from "svelte/reactivity";
import { answeredByYou, decided } from "../coordinator/questions";
import type { BoardEntry, SessionId, TaskId } from "../lib/protocol";
import type { Phone } from "./phone.svelte";

let { phone, task, lead }: { phone: Phone; task: TaskId; lead: SessionId } = $props();

/** Minutes are enough: these lines last an hour or a day. */
let now = $state(Date.now());
$effect(() => {
  const timer = setInterval(() => (now = Date.now()), 60_000);
  return () => clearInterval(timer);
});

type Row = { key: string; label: string; question: BoardEntry; text: string; answer: string; options: string[] };

const rows = $derived.by((): Row[] => {
  const boards = new Map([[task, phone.boards.get(task) ?? []]]);
  const tasks = new Map([[task, lead]]);
  const none = new Set<string>();
  const byOvra = decided(boards, tasks, none, now).map((d) => ({
    key: d.key,
    label: "Decided for you after 30 minutes",
    question: d.question,
    text: d.text,
    answer: d.choices.options?.[d.taken] ?? "",
    options: d.choices.options ?? [],
  }));
  const byYou = answeredByYou(boards, tasks, none, now)
    // A settings change is undone where it was made: on the computer.
    .filter((a) => a.question.body.kind === "question" && !a.question.body.settings?.length)
    .map((a) => ({
      key: a.key,
      label: "You answered",
      question: a.question,
      text: a.question.body.kind === "question" ? a.question.body.text : "",
      answer: a.answer,
      options: a.options,
    }));
  return [...byOvra, ...byYou];
});

const open = new SvelteSet<string>();
let sending = $state(false);

async function change(row: Row, option: string): Promise<void> {
  if (sending) return;
  sending = true;
  if (await phone.change(task, row.question, option)) open.delete(row.key);
  sending = false;
}
</script>

{#each rows as row (row.key)}
  {@const others = row.options.filter((o) => o !== row.answer)}
  <section class="card" aria-label={row.label} data-testid="answered">
    <p class="label">{row.label}</p>
    <p class="q">{row.text}</p>
    <div class="line">
      <span class="a">{row.answer}</span>
      {#if others.length > 0}
        <button
          type="button"
          class="btn sm"
          aria-expanded={open.has(row.key)}
          onclick={() => (open.has(row.key) ? open.delete(row.key) : open.add(row.key))}>Change</button
        >
      {/if}
    </div>
    {#if open.has(row.key)}
      <div class="options">
        {#each others as option (option)}
          <button type="button" class="btn tall" aria-disabled={sending} onclick={() => void change(row, option)}
            >{option}</button
          >
        {/each}
      </div>
    {/if}
  </section>
{/each}

<style>
  .card {
    gap: var(--sp-2);
    margin-bottom: var(--sp-3);
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .label {
    font: var(--t-caption);
    color: var(--text-2);
  }
  .line {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
  }
  .a {
    flex: 1;
    min-width: 0;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .options {
    display: grid;
    gap: var(--sp-2);
  }
</style>
