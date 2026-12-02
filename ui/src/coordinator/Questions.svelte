<script lang="ts">
// The open questions for the person, on the Coordinator page
// (docs/specs/deferred-questions.md): grouped by task, one row each with the
// answer that will be sent, the options only when a row is opened, one Send.
// Agents keep working while these wait; nothing is sent before Send.
import { SvelteMap } from "svelte/reactivity";
import { taskBoards } from "../board/boards.svelte";
import type { Need } from "../needs/queue";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { groups, type Row, toSend } from "./questions";

let {
  list,
  title,
  onreply,
}: {
  /** The Needs you list, already limited to the project. */
  list: readonly Need[];
  /** A task's name by its lead session. */
  title: (lead: string) => string;
  /** Opens a task, for a question answered in words. */
  onreply: (lead: string) => void;
} = $props();

const { transport } = useOvra();
const boards = taskBoards(transport);

const picked = new SvelteMap<string, number>();
let open = $state<string | null>(null);
let busy = $state(false);
let failed = $state(false);
let block = $state<HTMLElement>();

const drawn = $derived(groups(list, picked));
const sending = $derived(toSend(drawn));

function toggle(row: Row): void {
  open = open === row.key ? null : row.key;
}

function pick(row: Row, option: number): void {
  picked.set(row.key, option);
}

async function send(): Promise<void> {
  if (busy || sending.length === 0) return;
  busy = true;
  failed = false;
  try {
    for (const answer of sending) await boards.answer(answer.task, answer.question, answer.text);
    open = null;
  } catch {
    failed = true;
  } finally {
    busy = false;
  }
}

/** Arrows move between rows, digits pick an option of the open row, Mod+Enter sends. */
function keydown(event: KeyboardEvent): void {
  if (event.code === "Enter" && (event.metaKey || event.ctrlKey)) {
    event.preventDefault();
    void send();
    return;
  }
  if (event.code === "ArrowDown" || event.code === "ArrowUp") {
    const rows = [...(block?.querySelectorAll<HTMLElement>("[data-row]") ?? [])];
    const at = rows.findIndex((r) => r.contains(document.activeElement));
    const next = rows[at + (event.code === "ArrowDown" ? 1 : -1)];
    if (at < 0 || !next) return;
    event.preventDefault();
    next.focus();
    return;
  }
  const digit = /^Digit([1-4])$/.exec(event.code);
  if (!digit || open === null) return;
  const row = drawn.flatMap((g) => g.rows).find((r) => r.key === open);
  const option = Number(digit[1]) - 1;
  if (!row || option >= (row.choices.options?.length ?? 0)) return;
  event.preventDefault();
  pick(row, option);
}
</script>

{#if drawn.length > 0}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <section class="questions" aria-label="Questions for you" data-testid="coordinator-questions" bind:this={block} onkeydown={keydown}>
    {#each drawn as group (group.lead)}
      <p class="task">{title(group.lead)}</p>
      <ul class="box">
        {#each group.rows as row (row.key)}
          {@const options = row.choices.options ?? []}
          <li>
            {#if row.answer !== null}
              <button
                type="button"
                class="row"
                data-row
                aria-expanded={open === row.key}
                title={row.text}
                onclick={() => toggle(row)}
              >
                <span class="q">{row.text}</span>
                <span class="a">{options[row.answer]}</span>
                <span class="chev" class:down={open === row.key}><Icon name="chevron-right" small /></span>
              </button>
              {#if open === row.key}
                <div class="more">
                  <div class="opts" role="radiogroup" aria-label={row.text}>
                    {#each options as option, i (i)}
                      <button
                        type="button"
                        role="radio"
                        class="opt"
                        aria-checked={row.answer === i}
                        onclick={() => pick(row, i)}
                      >
                        <span class="dot"></span>
                        <span class="l">{option}</span>
                        {#if row.choices.consequences?.[i]}<span class="c">{row.choices.consequences[i]}</span>{/if}
                      </button>
                    {/each}
                  </div>
                  {#if row.choices.reason || row.choices.meanwhile}
                    <p class="fine">
                      {row.choices.reason ?? ""}{row.choices.reason && row.choices.meanwhile ? " " : ""}{row.choices.meanwhile
                        ? `Meanwhile: ${row.choices.meanwhile}`
                        : ""}
                    </p>
                  {/if}
                </div>
              {/if}
            {:else}
              <div class="row still">
                <span class="q" title={row.text}>{row.text}</span>
                <button type="button" class="btn sm" data-row onclick={() => onreply(group.lead)}>Reply</button>
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/each}
    {#if sending.length > 0}
      <p class="send">
        <span>{failed ? "Could not send every answer. Try again." : "Each row shows the answer that will be sent. Open a row to change it."}</span>
        <button type="button" class="btn primary" disabled={busy} onclick={() => void send()}
          >Send {sending.length} {sending.length === 1 ? "answer" : "answers"}</button
        >
      </p>
    {/if}
  </section>
{/if}

<style>
  .questions {
    display: flex;
    flex-direction: column;
  }
  .task {
    margin: var(--sp-4) 0 var(--sp-2) !important;
    color: var(--text-2);
    font: var(--t-caption) !important;
  }
  .task:first-child {
    margin-top: 0 !important;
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
    width: 100%;
    min-height: var(--ctl-lg);
    padding: var(--sp-2) var(--sp-4);
    color: var(--text);
    font: var(--t-body);
    text-align: start;
    background: none;
    border: 0;
  }
  button.row:hover {
    background: var(--s3);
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
    max-width: 45%;
    overflow: hidden;
    color: var(--text-2);
    font: var(--t-small);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .chev {
    display: inline-flex;
    flex: none;
    color: var(--text-2);
  }
  .chev.down {
    transform: rotate(90deg);
  }
  .more {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding: 0 var(--sp-4) var(--sp-3);
  }
  .opts {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  .opt {
    display: grid;
    grid-template-columns: 16px 1fr;
    gap: 0 var(--sp-3);
    align-items: center;
    padding: var(--sp-2) var(--sp-3);
    color: var(--text);
    text-align: start;
    background: var(--s1);
    border: 1px solid var(--separator);
    border-radius: var(--r-md);
  }
  .opt:hover {
    background: var(--s3);
  }
  .opt[aria-checked="true"] {
    border-color: var(--accent);
  }
  .dot {
    width: 14px;
    height: 14px;
    border: 1.5px solid var(--text-2);
    border-radius: 50%;
  }
  .opt[aria-checked="true"] .dot {
    border: 4.5px solid var(--accent);
  }
  .l {
    font: var(--t-small);
    font-weight: 500;
  }
  .c {
    grid-column: 2;
    color: var(--text-2);
    font: var(--t-caption);
    font-weight: 400;
  }
  .fine {
    margin: 0 !important;
    color: var(--text-2);
    font: var(--t-caption) !important;
    font-weight: 400 !important;
  }
  .send {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-3);
    margin-top: var(--sp-4) !important;
  }
  .send span {
    flex: 1;
    min-width: 12rem;
    color: var(--text-2);
    font: var(--t-small);
  }
  :focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
</style>
