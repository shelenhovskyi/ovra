<script lang="ts">
// What the person decided on the Coordinator page: each answer in the
// person's bubble, the question small over it (owner picked E, 2026-12-10).
// Change (another option, or the task to say it there) is in the bubble's
// context menu, by right-click or Shift+F10 on it: a button that showed under
// the pointer made the conversation jump (owner, 2026-12-11). And a
// quiet line "Allowed …" with Undo, which takes the sites out of the project's
// network list again and tells the task on its board. The lines stand where
// the answer was given in the conversation and stay there (owner,
// 2026-12-08, variant B: gathered at the end they read as spam).
import { taskBoards } from "../board/boards.svelte";
import type { ProjectId } from "../lib/protocol";
import { isMenuKey, type MenuAnchor, openContextMenu } from "../menu/context-menu.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { type Answered, askedLine, changeNote, undoNote } from "./questions";

let { rows, project, onseen }: { rows: readonly Answered[]; project: ProjectId; onseen: (keys: string[]) => void } =
  $props();

const { transport, workspace } = useOvra();
const boards = taskBoards(transport);
let failed = $state<string | null>(null);

/** What the line says before the answer: the sites allowed, a setting applied, else the question itself. */
function said(row: Answered): string {
  if (row.sites)
    return `Allowed ${row.sites.map((s) => (s.port === undefined ? s.host : `${s.host}:${s.port}`)).join(", ")}`;
  if (row.answer.startsWith("Applied:")) return `Applied: ${row.answer.slice("Applied:".length).trim()}`;
  return askedLine(row.question);
}
/** The answer, where the line is a question. */
const answerOf = (row: Answered): string | null => (row.sites || row.answer.startsWith("Applied:") ? null : row.answer);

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

/** Change: each other option, or, with none, the task to say it there. */
function menu(at: MenuAnchor, row: Answered): void {
  const others = row.options.filter((o) => o !== row.answer);
  openContextMenu(
    at,
    others.length === 0
      ? [{ label: "Change in the task", run: () => workspace.openTask(row.lead) }]
      : others.map((option) => ({ label: `Change to ${option}`, run: () => change(row, option) })),
  );
}
</script>

{#if rows.length > 0}
  <section class="answered" aria-label="You decided" data-testid="coordinator-answered">
    <ul class="box">
      {#each rows as row (row.key)}
        {@const answer = answerOf(row)}
        <!-- The bubble takes the focus so the keyboard reaches its menu (Shift+F10 or the menu key), as a
             message in a chat app does; it stays a list item. -->
        <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
        <li
          data-testid="coordinator-answered-row"
          class:said={answer !== null}
          tabindex={answer !== null ? 0 : undefined}
          title={answer !== null ? "Right-click to change" : undefined}
          oncontextmenu={answer !== null ? (event) => menu(event, row) : undefined}
          onkeydown={answer !== null ? (event) => isMenuKey(event) && menu(event, row) : undefined}
        >
          {#if answer !== null}
            <!-- The person's answer is their words: the bubble everything they say has, the question small
                 over it (owner picked E, 2026-12-10). -->
            <span class="visually-hidden">You answered </span>
            <p class="q">{said(row)}</p>
            <p class="a">{answer}</p>
          {:else}
            <div class="row">
              <Icon name="check" small />
              <span class="what">{said(row)}</span>
              {#if row.sites}
                <button type="button" class="btn quiet sm" onclick={() => void undo(row)}>Undo</button>
              {/if}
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
    gap: var(--sp-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  /* A line about the work: Applied, Allowed. */
  .row {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
    font: var(--t-line);
    color: var(--text-2);
  }
  .what {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .row > :global(svg) {
    flex: none;
    color: var(--text-3);
  }
  .said {
    align-self: flex-end;
    max-width: 85%;
    padding: var(--sp-3) var(--sp-5);
    background: var(--bubble);
    border-radius: var(--r-bubble);
  }
  .q,
  .a {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .q {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    font: var(--t-line);
    color: var(--text-2);
  }
  .a {
    font: var(--t-talk);
    white-space: pre-wrap;
  }
  .end {
    margin: var(--sp-1) 0 0;
    color: var(--text-2);
    font: var(--t-small);
  }
</style>
