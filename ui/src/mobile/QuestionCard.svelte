<script lang="ts">
// One question an agent asked the person on its task's board
// (docs/specs/deferred-questions.md): the question, its options with what
// each leads to, the recommended one first in the accent. One tap answers;
// the options wait ARM_MS after the card appears, as approvals do, so the
// tap that opened the task cannot answer it. A question without options
// takes an answer in words, sent to the board.
import { onDestroy } from "svelte";
import { ARM_MS } from "../approvals/queue.svelte";
import type { BoardEntry, TaskId } from "../lib/protocol";
import { askLines } from "../needs/ask";
import type { Phone } from "./phone.svelte";

let { phone, task, entry }: { phone: Phone; task: TaskId; entry: BoardEntry } = $props();

const body = $derived(entry.body.kind === "question" ? entry.body : null);
const options = $derived(body?.options ?? []);
const lines = $derived(askLines(body ?? { text: "" }));
/** An action (sign in, plug in a device): Done once it is, and the fallback. */
const done = $derived(body?.done ? [body.done, ...(body.fallback ? [body.fallback] : [])] : []);
let armed = $state(false);
let sending = $state(false);
let words = $state("");
const timer = setTimeout(() => (armed = true), ARM_MS);
onDestroy(() => clearTimeout(timer));

async function pick(option: string): Promise<void> {
  if (!armed || sending) return;
  sending = true;
  await phone.answer(task, entry.id, option);
  sending = false;
}

async function send(event: SubmitEvent): Promise<void> {
  event.preventDefault();
  const text = words.trim();
  if (!text || sending) return;
  sending = true;
  if (await phone.answer(task, entry.id, text)) words = "";
  sending = false;
}
</script>

{#if body}
  <article class="card" aria-labelledby="q-{task}-{entry.id}" data-testid="question">
    <h2 id="q-{task}-{entry.id}">{lines.title}</h2>
    {#if lines.more}<p class="more">{lines.more}</p>{/if}
    {#if done.length > 0}
      <div class="options">
        {#each done as label, i (i)}
          <button
            type="button"
            class="btn"
            class:primary={i === 0}
            aria-disabled={!armed || sending}
            onclick={() => void pick(label)}>{label}</button
          >
        {/each}
      </div>
    {:else if options.length > 0}
      <div class="options">
        {#each options as option, i (i)}
          <button
            type="button"
            class="btn"
            class:primary={body.recommended === i}
            aria-disabled={!armed || sending}
            onclick={() => void pick(option)}
          >
            <span>{option}</span>
            {#if body.consequences?.[i]}<span class="c">{body.consequences[i]}</span>{/if}
          </button>
        {/each}
      </div>
      {#if body.reason}<p class="fine">Recommended: {body.reason}</p>{/if}
    {:else}
      <form class="words" onsubmit={send}>
        <input aria-label="Your answer" autocomplete="off" bind:value={words} />
        <button type="submit" class="btn primary" aria-disabled={!words.trim() || sending}>Answer</button>
      </form>
    {/if}
  </article>
{/if}

<style>
  .card {
    display: grid;
    gap: var(--sp-3);
    padding: var(--sp-4);
    background: var(--s2);
    border: 1px solid var(--separator);
    border-radius: var(--r-lg);
  }
  .more {
    margin: 0;
    color: var(--text-2);
    overflow-wrap: anywhere;
  }
  h2 {
    margin: 0;
    font: var(--t-headline);
    overflow-wrap: anywhere;
  }
  .options {
    display: grid;
    gap: var(--sp-2);
  }
  .options .btn {
    display: grid;
    justify-items: start;
    height: auto;
    min-height: var(--ctl-lg);
    padding: var(--sp-2) var(--sp-4);
    text-align: start;
    white-space: normal;
    border-radius: var(--r-md);
  }
  .c {
    font: var(--t-caption);
    font-weight: 400;
    opacity: 0.8;
  }
  .words {
    display: flex;
    gap: var(--btn-gap);
  }
  .words input {
    flex: 1;
    min-width: 0;
  }
  .fine {
    margin: 0;
    color: var(--text-2);
    font: var(--t-caption);
  }
</style>
