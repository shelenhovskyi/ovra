<script lang="ts">
// What Ovra decided for the person after 30 minutes without an answer
// (docs/specs/deferred-questions.md): one row each with the option taken,
// Change to pick another (a note on the task's board tells the agent), and
// Got it to put the list away.
import { SvelteSet } from "svelte/reactivity";
import { taskBoards } from "../board/boards.svelte";
import { useOvra } from "../shell/context";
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
  <section class="decided" aria-label="Decided for you" data-testid="coordinator-decided">
    <p class="label">Decided for you after 30 minutes</p>
    <ul class="box">
      {#each rows as row (row.key)}
        {@const options = row.choices.options ?? []}
        <li>
          <div class="row">
            <span class="q" title={row.text}>{row.text}</span>
            <span class="a">{options[row.taken]}</span>
            <button type="button" class="btn sm" aria-expanded={open.has(row.key)} onclick={() => (open.has(row.key) ? open.delete(row.key) : open.add(row.key))}
              >Change</button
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
    <p class="end">
      {#if failed}<span role="alert">Could not change it. Try again.</span>{/if}
      <button type="button" class="btn sm" onclick={() => onseen(rows.map((r) => r.key))}>Got it</button>
    </p>
  </section>
{/if}

<style>
  .decided {
    margin-bottom: var(--sp-4);
  }
  .label {
    margin: 0 0 var(--sp-2) !important;
    color: var(--text-2);
    font: var(--t-caption) !important;
  }
  .box {
    margin: 0;
    padding: 0;
    overflow: hidden;
    list-style: none;
    background: var(--s2);
    border: 1px solid var(--separator);
    border-radius: var(--r-md);
  }
  .box > li + li {
    border-top: 1px solid var(--separator);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    min-height: var(--ctl-lg);
    padding: var(--sp-2) var(--sp-2) var(--sp-2) var(--sp-4);
  }
  .q {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .a {
    flex: none;
    max-width: 40%;
    overflow: hidden;
    color: var(--text-2);
    font: var(--t-small);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .others {
    display: flex;
    flex-wrap: wrap;
    gap: var(--btn-gap);
    padding: 0 var(--sp-4) var(--sp-3);
  }
  .end {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--sp-3);
    margin-top: var(--sp-2) !important;
    color: var(--text-2);
    font: var(--t-small) !important;
  }
</style>
