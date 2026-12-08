<script lang="ts">
// What Ovra decided for the person after 30 minutes without an answer
// (docs/specs/deferred-questions.md): one quiet line each, a clock (its
// tooltip and a screen reader say "Decided for you"), the question and the
// option taken, with no sentence of Ovra's own, and Change to pick another (a note
// on the task's board tells the agent). The lines stand where Ovra decided in
// the conversation and stay there (owner, 2026-12-08, variant B).
import { SvelteSet } from "svelte/reactivity";
import { taskBoards } from "../board/boards.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { changeNote, type Decided } from "./questions";

let { rows, onseen }: { rows: readonly Decided[]; onseen: (keys: string[]) => void } = $props();

const { transport } = useOvra();
const boards = taskBoards(transport);
const open = new SvelteSet<string>();
let failed = $state(false);

async function change(row: Decided, option: string): Promise<void> {
  failed = false;
  try {
    await transport.call({ method: "board.post", params: { task: row.task, text: changeNote(row.question, option) } });
    boards.watch(row.task);
    onseen([row.key]);
  } catch {
    failed = true;
  }
}
</script>

{#if rows.length > 0}
  <section aria-label="Decided for you" data-testid="coordinator-decided">
    <ul class="box">
      {#each rows as row (row.key)}
        {@const options = row.choices.options ?? []}
        <li>
          <div class="row">
            <span class="mark" title="Decided for you after 30 minutes"><Icon name="clock" small /></span>
            <span class="a" title={row.text}
              ><span class="visually-hidden">{"Decided for you: "}</span>{row.text} <b>{options[row.taken]}</b></span
            >
            <button
              type="button"
              class="btn quiet sm"
              aria-expanded={open.has(row.key)}
              onclick={() => (open.has(row.key) ? open.delete(row.key) : open.add(row.key))}>Change</button
            >
          </div>
          {#if open.has(row.key)}
            <div class="others">
              {#each options as option, i (i)}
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
  .mark {
    display: inline-flex;
    flex: none;
    color: var(--text-3);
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
