<script lang="ts">
// One question an agent asked the person on its task's board
// (docs/specs/deferred-questions.md): the question, its options with what
// each leads to, the recommended one first in the accent. One tap answers;
// the options wait ARM_MS after the card appears, as approvals do, so the
// tap that opened the task cannot answer it. A question without options
// takes an answer in words, sent to the board; one with options takes one
// too under "Other", as the computer's question cards do. A settings request
// or an agreement shows its changes and Apply (or Agree) when the phone may
// make each of them (`phoneApplies`); otherwise it waits for the computer.
import { onDestroy, type Snippet } from "svelte";
import { ARM_MS } from "../approvals/queue.svelte";
import { SKIPPED } from "../board/boards.svelte";
import PickSeveral from "../kit/PickSeveral.svelte";
import type { BoardEntry, TaskId } from "../lib/protocol";
import { askLines } from "../needs/ask";
import { AppliedSome, appliedAnswer, apply, describe, NOT_APPLIED, phoneApplies } from "../requests/changes";
import Icon from "../shell/Icon.svelte";
import type { Phone } from "./phone.svelte";

let {
  phone,
  task,
  entry,
  head,
}: {
  phone: Phone;
  task: TaskId;
  entry: BoardEntry;
  /** A line above it: what kind of card and whose project, on Needs you. */
  head?: Snippet;
} = $props();

const body = $derived(entry.body.kind === "question" ? entry.body : null);
/** Which part asks, as on the computer's card; the task's own agent goes unnamed (round 13, PHN-3). */
const asker = $derived(entry.author.kind === "worker" ? entry.author.name : null);
const options = $derived(body?.options ?? []);
const lines = $derived(askLines(body ?? { text: "" }));
/** An action (sign in, plug in a device): Done once it is, and the fallback. */
const done = $derived(body?.done ? [body.done, ...(body.fallback ? [body.fallback] : [])] : []);
let armed = $state(false);
let sending = $state(false);
let words = $state("");
/** Own words open under the choices ("Other"), as on the computer's cards. */
let other = $state(false);
let otherButton = $state<HTMLButtonElement>();
/** The asking task's lead: the session a change names. */
const lead = $derived.by(() => {
  const coordinator = phone.tasks.find((t) => t.id === task)?.coordinator;
  return phone.sessions.find((s) => s.id === coordinator);
});
const settings = $derived(body?.settings ?? []);
/** Every change one the phone may make, for a task still there. */
const applies = $derived(settings.length > 0 && !!lead && settings.every((c) => phoneApplies(c, phone.changeAccess)));
const changeLines = $derived(
  lead
    ? settings.map((change) =>
        describe(change, { session: lead, newTasks: null, here: { sandbox: true, computer: "your computer" } }),
      )
    : [],
);
let applyError = $state<string | null>(null);
const timer = setTimeout(() => (armed = true), ARM_MS);
onDestroy(() => clearTimeout(timer));

async function pick(option: string): Promise<void> {
  if (!armed || sending) return;
  sending = true;
  await phone.answer(task, entry.id, option);
  sending = false;
}

/** Makes the changes as the person, then answers as the computer's card does. */
async function applyAll(): Promise<void> {
  if (!armed || sending || !lead) return;
  sending = true;
  applyError = null;
  try {
    await apply(phone.transport, lead, settings);
    await phone.answer(task, entry.id, appliedAnswer(changeLines));
  } catch (err) {
    const made = err instanceof AppliedSome ? err.made : 0;
    const why = err instanceof Error ? err.message : String(err);
    applyError = made > 0 ? `${made} of ${settings.length} applied, then: ${why}` : why;
  } finally {
    sending = false;
  }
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
    {#if head}{@render head()}{/if}
    <h2 id="q-{task}-{entry.id}">{lines.title}</h2>
    {#if asker}<p class="fine asker" data-testid="question-asker">{asker} asks</p>{/if}
    {#if lines.more}<p class="more">{lines.more}</p>{/if}
    {#if applies}
      <ul class="changes" data-testid="settings-request">
        {#each changeLines as line, i (i)}
          <li>
            <span>{line.text}</span>
            {#if line.risk}<span class="fine">{line.risk}</span>{/if}
          </li>
        {/each}
      </ul>
      {#if applyError}<p class="error" role="alert">{applyError}</p>{/if}
      <div class="options pair">
        <button type="button" class="btn" aria-disabled={!armed || sending} onclick={() => void pick(NOT_APPLIED)}
          >Not now</button
        >
        <button type="button" class="btn primary" aria-disabled={!armed || sending} onclick={() => void applyAll()}
          >{body.agreement ? "Agree" : "Apply"}</button
        >
      </div>
    {:else if settings.length > 0}
      <!-- The rest waits for the computer: Bypass, a project's rules or network list, a call Claude stopped. -->
      <p class="fine">
        {settings.some((s) => s.key === "once")
          ? "Claude's check stopped a step. Answer it on your computer."
          : "This asks to change a setting. Answer it on your computer."}
      </p>
    {:else if done.length > 0}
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
        {@render otherChoice()}
      </div>
      {#if other}{@render wordsForm()}{/if}
    {:else if options.length > 0 && body.multiple}
      <!-- Several may be picked: ticks and one Answer (owner, 2026-12-08). -->
      <PickSeveral
        {options}
        recommended={body.recommended}
        reason={body.reason}
        label={body.text}
        disabled={!armed || sending}
        more={otherChoice}
        onanswer={(text) => void pick(text)}
      />
      {#if other}{@render wordsForm()}{/if}
    {:else if options.length > 0}
      <div class="options">
        {#each options as option, i (i)}
          <button
            type="button"
            class="btn tall"
            class:primary={body.recommended === i}
            aria-disabled={!armed || sending}
            onclick={() => void pick(option)}
          >
            <span>{option}</span>
            {#if body.consequences?.[i]}<span class="c">{body.consequences[i]}</span>{/if}
          </button>
        {/each}
        {@render otherChoice()}
      </div>
      {#if other}{@render wordsForm()}{/if}
      {#if body.reason}<p class="fine">Recommended: {body.reason}</p>{/if}
    {:else}
      {@render wordsForm()}
    {/if}
  </article>
{/if}

{#snippet otherChoice()}
  <button
    type="button"
    class="btn quiet"
    aria-expanded={other}
    bind:this={otherButton}
    onclick={() => (other = !other)}><Icon name="reply" small />Other</button
  >
  <!-- A question that no longer matters goes with one tap, as on the computer (round 13, PHN-2). -->
  <button
    type="button"
    class="btn quiet"
    data-testid="question-skip"
    aria-disabled={!armed || sending}
    onclick={() => void pick(SKIPPED)}>Skip</button
  >
{/snippet}

{#snippet wordsForm()}
  <form class="words" onsubmit={send}>
    <!-- svelte-ignore a11y_autofocus -->
    <input
      aria-label="Answer in your words"
      placeholder="Answer in your words"
      autocomplete="off"
      autofocus={other}
      bind:value={words}
      onkeydown={(event) => {
        if (event.key !== "Escape" || !other) return;
        other = false;
        otherButton?.focus();
      }}
    />
    <button type="submit" class="btn primary" aria-disabled={!words.trim() || sending}>Answer</button>
  </form>
{/snippet}

<style>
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
  .c {
    font: var(--t-caption);
    font-weight: 400;
    opacity: 0.8;
  }
  .pair {
    grid-template-columns: 1fr 1fr;
  }
  .changes {
    display: grid;
    gap: var(--sp-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .changes li {
    display: grid;
    gap: var(--sp-1);
    overflow-wrap: anywhere;
  }
  .error {
    margin: 0;
    color: var(--danger);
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
