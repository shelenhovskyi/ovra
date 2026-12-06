<script lang="ts">
// What the person decided on the Coordinator page, for an hour (owner,
// 2026-12-05, variant 8 A): one quiet line each, "You answered: …" with
// Change right after it (another option, or the task to say it there), and
// "You allowed …" with Undo, which takes the sites out of the project's
// network list again and tells the task on its board. No "Got it": the rows
// go by themselves (owner, 2026-12-06: two stacked buttons said nothing).
import { SvelteSet } from "svelte/reactivity";
import { taskBoards } from "../board/boards.svelte";
import type { ProjectId } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { type Answered, changeNote, undoNote } from "./questions";

let { rows, project, onseen }: { rows: readonly Answered[]; project: ProjectId; onseen: (keys: string[]) => void } =
  $props();

const { transport, workspace } = useOvra();
const boards = taskBoards(transport);
const open = new SvelteSet<string>();
let failed = $state<string | null>(null);

function said(row: Answered): string {
  if (row.sites)
    return `You allowed ${row.sites.map((s) => (s.port === undefined ? s.host : `${s.host}:${s.port}`)).join(", ")}`;
  if (row.answer.startsWith("Applied:")) return `You applied: ${row.answer.slice("Applied:".length).trim()}`;
  return `You answered: ${row.answer}`;
}

async function post(row: Answered, text: string): Promise<void> {
  await transport.call({ method: "board.post", params: { task: row.task, text } });
  boards.watch(row.task);
  onseen([row.key]);
}

async function change(row: Answered, option: string): Promise<void> {
  failed = null;
  try {
    await post(row, changeNote(row.question, option));
  } catch {
    failed = "Could not change it. Try again.";
  }
}

async function undo(row: Answered): Promise<void> {
  const sites = row.sites ?? [];
  failed = null;
  try {
    const now = await transport.call({ method: "netproxy.get_allowlist", params: { project } });
    const hosts = now.data.project.hosts.filter((h) => !sites.some((s) => s.host === h.host && s.port === h.port));
    await transport.call({ method: "netproxy.set_allowlist", params: { project, allowlist: { hosts } } });
    await post(row, undoNote(row.question, sites));
  } catch {
    failed = "Could not undo it. Try again.";
  }
}

/** Change on an answer with no other option to pick opens the task, to say it there. */
function changeRow(row: Answered): void {
  if (row.options.filter((o) => o !== row.answer).length === 0) workspace.openTask(row.lead);
  else if (open.has(row.key)) open.delete(row.key);
  else open.add(row.key);
}
</script>

{#if rows.length > 0}
  <section class="answered" aria-label="You decided" data-testid="coordinator-answered">
    <ul class="box">
      {#each rows as row (row.key)}
        <li data-testid="coordinator-answered-row">
          <div class="row">
            <span class="a" title={row.question.body.kind === "question" ? row.question.body.text : undefined}>{said(row)}</span>
            {#if row.sites}
              <button type="button" class="btn quiet sm" onclick={() => void undo(row)}>Undo</button>
            {:else}
              <button type="button" class="btn quiet sm" aria-expanded={open.has(row.key)} onclick={() => changeRow(row)}>Change</button>
            {/if}
          </div>
          {#if open.has(row.key)}
            <div class="others">
              {#each row.options as option, i (i)}
                {#if option !== row.answer}
                  <button type="button" class="btn sm" onclick={() => void change(row, option)}>{option}</button>
                {/if}
              {/each}
            </div>
          {/if}
        </li>
      {/each}
    </ul>
    {#if failed}<p class="end" role="alert">{failed}</p>{/if}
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
    overflow-wrap: anywhere;
    color: var(--text-2);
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
