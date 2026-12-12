<script lang="ts">
// Everything answered for the person, one block (docs/specs/chat-style-a.md, 2): the Coordinator from their
// words, a rule of the project's, or Ovra after 30 minutes without an answer
// (docs/specs/deferred-questions.md). Each row: the task, the question, the answer, why in a quiet word, and
// Change: another option on the task's board for what Ovra took, the task's page for the rest. The block
// stands where the answers were given and stays there (owner, 2026-12-08, variant B).
import { SvelteSet } from "svelte/reactivity";
import { taskBoards } from "../board/boards.svelte";
import { useOvra } from "../shell/context";
import { type ForYouRow, reasonOf } from "./for-you";
import { changeNote } from "./questions";

let { rows, onseen = () => {} }: { rows: readonly ForYouRow[]; onseen?: (keys: string[]) => void } = $props();

const { transport, workspace } = useOvra();
const boards = taskBoards(transport);
const open = new SvelteSet<string>();
let failed = $state(false);

async function change(row: ForYouRow & { why: "waited" }, option: string): Promise<void> {
  failed = false;
  try {
    await transport.call({ method: "board.post", params: { task: row.task, text: changeNote(row.question, option) } });
    boards.watch(row.task);
    onseen([row.key]);
  } catch {
    failed = true;
  }
}

/** The answer a row gave. */
const answerOf = (row: ForYouRow): string => (row.why === "waited" ? (row.options[row.taken] ?? "") : row.answer);
</script>

{#if rows.length > 0}
  <section class="for-you" aria-labelledby="for-you-{rows[0]?.key}" data-testid="coordinator-for-you">
    <p class="head" id="for-you-{rows[0]?.key}">Answered for you</p>
    <ul class="box">
      {#each rows as row (row.key)}
        {@const reason = reasonOf(row)}
        <li data-testid="for-you-row">
          <div class="row">
            <span class="a" title="{row.title}: {row.text}"
              >{row.title}: {row.text} <b>{answerOf(row)}</b></span
            >
            <span class="why" title={reason}>{reason}</span>
            {#if row.why === "waited"}
              <button
                type="button"
                class="btn quiet sm"
                aria-expanded={open.has(row.key)}
                onclick={() => (open.has(row.key) ? open.delete(row.key) : open.add(row.key))}>Change</button
              >
            {:else}
              <button type="button" class="btn quiet sm" onclick={() => workspace.openTask(row.session)}>Change</button>
            {/if}
          </div>
          {#if row.why === "waited" && open.has(row.key)}
            <div class="others">
              {#each row.options as option, i (i)}
                {#if i !== row.taken}
                  <button type="button" class="btn sm" onclick={() => void change(row, option)}>{option}</button>
                {/if}
              {/each}
            </div>
          {/if}
        </li>
      {/each}
    </ul>
    {#if failed}<p class="end" role="alert">Could not change it. Try again.</p>{/if}
  </section>
{/if}

<style>
  .box {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
  }
  .a {
    min-width: 0;
    overflow: hidden;
    color: var(--text-2);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .for-you {
    padding: var(--sp-2) var(--sp-4);
    border: 1px solid var(--separator);
    border-radius: var(--r-xl);
  }
  .head {
    margin: 0 0 var(--sp-1);
    color: var(--text-3);
    font: var(--t-line);
    font-weight: 600;
  }
  /* Why it was answered: a quiet word, cut when long (the rule's words show whole in its tooltip). */
  .why {
    flex: 0 1 auto;
    max-width: 40%;
    overflow: hidden;
    padding: 0 var(--sp-2);
    color: var(--text-3);
    font: var(--t-line);
    white-space: nowrap;
    text-overflow: ellipsis;
    background: var(--s3);
    border-radius: var(--r-pill);
  }
  .row > :global(.btn) {
    margin-left: auto;
  }
  .a b {
    color: var(--text);
    font-weight: 500;
  }
  .others {
    display: flex;
    flex-wrap: wrap;
    gap: var(--btn-gap);
    margin-top: var(--sp-1);
  }
  .end {
    margin: var(--sp-1) 0 0;
    color: var(--text-2);
    font: var(--t-small);
  }
</style>
