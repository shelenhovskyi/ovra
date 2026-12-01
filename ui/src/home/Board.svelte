<script lang="ts">
// The board (docs/specs/redesign-board.md, 2.2): three columns, Needs you,
// Working and Finished, each scrolling on its own. It draws exactly three
// elements, the columns, so the shell's grid places them and lays a sheet
// over columns 2 and 3. Cards stay where they are drawn while the board is
// in use (columns.svelte.ts). Keys: Up and Down move inside a column, Tab
// goes to the next column, Enter opens, Shift+F10 opens a card's menu.
import { tick, untrack } from "svelte";
import { autoArchive } from "../agents/archive.svelte";
import { contextDrafts } from "../agents/context.svelte";
import { agentPrefs } from "../agents/prefs.svelte";
import { providers } from "../agents/providers.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { claudeAccounts } from "../agents/setup/claude-accounts.svelte";
import ProjectTrust from "../agents/setup/ProjectTrust.svelte";
import { trustWaiting } from "../agents/setup/trust-state.svelte";
import { isBusy, isEnded } from "../agents/status";
import { approvalQueue } from "../approvals/queue.svelte";
import { taskBoards } from "../board/boards.svelte";
import { Away, BREAK_MS } from "../focus/away.svelte";
import { reviewInbox } from "../inbox/reviews.svelte";
import { registerCommand } from "../keys/commands";
import { announce } from "../kit/announce.svelte";
import { clock, tickClock } from "../kit/clock.svelte";
import { afterPaint, glide, measure, type Place } from "../kit/motion";
import type { SessionId } from "../lib/protocol";
import { isMenuKey, type MenuAnchor, openContextMenu } from "../menu/context-menu.svelte";
import { liveNeeds } from "../needs/live.svelte";
import { provideSearchExtras } from "../palette/extras";
import type { Entry } from "../palette/sources";
import { openTask, sheetKey, sheetMemory } from "../sheet/memory.svelte";
import { useOvra } from "../shell/context";
import { due, finishedAt, known } from "./archive";
import Card from "./Card.svelte";
import ComposerField from "./Composer.svelte";
import { agentsLine, type Card as CardData, COLUMNS, type Column, cards, factsOf } from "./cards";
import { Columns } from "./columns.svelte";
import { type HandOff, handOffs } from "./hand-off.svelte";
import { Composer } from "./new-task.svelte";
import Rename from "./Rename.svelte";
import type { Notice } from "./Started.svelte";

/** From this many cards on, every card is two lines. */
const COMPACT_FROM = 12;

const { transport, workspace } = useOvra();
const sessions = agentSessions(transport);
const approvals = approvalQueue(transport);
const boards = taskBoards(transport);
const inbox = reviewInbox(transport);
const columns = new Columns();
const accounts = claudeAccounts(transport);
const agents = providers(transport);
const composer = new Composer(sessions, accounts, contextDrafts(transport), () => workspace.project?.id ?? null, {
  prefs: agentPrefs,
  startable: () => agents.startable,
});
let field = $state<ReturnType<typeof ComposerField>>();
/** How tall the Coordinator field is: Needs you scrolls clear of it. */
let composerHeight = $state(0);

const project = $derived(workspace.project);
const waiting = liveNeeds(transport);
const all = $derived(project ? cards(factsOf(sessions, approvals, boards, project.id, waiting.list)) : []);
/** The Needs you count is the one list's, for this project's tasks. */
const needsCount = $derived(waiting.list.filter((n) => all.some((c) => c.id === n.lead)).length);
const capacity = $derived(project ? sessions.capacity.get(project.id) : undefined);
const compact = $derived(columns.size >= COMPACT_FROM);
const open = $derived(workspace.place.sheet?.kind === "task" ? workspace.place.sheet.session : null);
/**
 * The card just pressed: it is marked at once, and its sheet mounts after
 * that frame is drawn, so the last card's mark never lingers while a heavy
 * sheet is built.
 */
let picked = $state<SessionId | null>(null);
const chosen = $derived(picked ?? open);

/** The line over the Coordinator field, until dismissed. */
let notice = $state<Notice | null>(null);

/** The card of each column the keyboard comes back to. */
const active = $state<Record<Column, SessionId | null>>({ needs: null, working: null, finished: null });
const now = $derived(clock.now);

$effect(() => {
  if (!project) return;
  sessions.show(project.id).catch(() => {});
  accounts.load(project.id).catch(() => {});
});

// Mod+N opens the Coordinator field from anywhere, the same one as a press;
// a sheet that hides the board gives column 1 back first (plan section 8, item 2).
$effect(() => registerCommand({ id: "agents.new_session", title: "New task", keys: "Mod+N", run: () => openField() }));
// The classic window's "Agent history": the board's Earlier tasks.
$effect(() =>
  registerCommand({
    id: "agents.history",
    title: "Earlier tasks",
    category: "Agents",
    keywords: ["history", "archived", "past tasks", "search", "resume", "continue"],
    run: () => workspace.openSheet({ kind: "earlier" }),
  }),
);

// "Search or run" finds the tasks by title, and hands the typed text to a
// new task or to the open one (palette/extras.ts).
$effect(() =>
  provideSearchExtras({
    entries: () =>
      all.map((card) => ({
        id: `task:${card.id}`,
        label: card.title,
        detail: name(card.column),
        group: "Tasks",
        run: () => openTask(workspace, card.id),
      })),
    forText: (text) => {
      if (!text) return [];
      const rows: Entry[] = [
        { id: "ask:new", label: text, category: "New task", group: "Ask agent", run: () => startTyped(text) },
      ];
      const session = open ? sessions.byId.get(open) : undefined;
      if (session && !isEnded(session.status)) {
        const id = session.id;
        const title = session.title || "New task";
        rows.push({
          id: "ask:send",
          label: text,
          category: "Send",
          group: "Ask agent",
          detail: `to "${title}"`,
          run: () => sendTyped(id, title, text),
        });
      }
      return rows;
    },
  }),
);

/** Starts `text` as a task through the Coordinator at once; the field keeps what the person was writing. */
async function startTyped(text: string): Promise<void> {
  const draft = composer.text;
  composer.take({ text, how: "coordinator" });
  if ((await composer.start()) === null) return openField();
  composer.text = draft;
  started();
}

/** Sends `text` to the open task: now while it waits, after this step while it works. */
async function sendTyped(id: SessionId, title: string, text: string): Promise<void> {
  try {
    if (sessions.byId.get(id)?.status.state === "idle") await sessions.send(id, text);
    else await sessions.queue(id, text);
    notice = { text: `Sent to "${title}"`, open: () => openTask(workspace, id) };
  } catch (err) {
    notice = { text: `Could not send to "${title}": ${err instanceof Error ? err.message : String(err)}` };
  }
}
/** The board is hidden under a sheet: the field opens over it, as a dialog, and the sheet stays as it was. */
let floating = $state(false);
let floatField = $state<ReturnType<typeof ComposerField>>();
// Close, Escape or a press on the shade puts the field away.
$effect(() => {
  if (floating && !composer.open) floating = false;
});

async function openField(): Promise<void> {
  const sheet = workspace.place.sheet;
  if (sheet && sheetMemory.of(sheetKey(sheet)).wide) {
    composer.open = true;
    floating = true;
    await tick();
    await floatField?.focus();
    return;
  }
  await field?.focus();
}

// What a task's sheet handed over: "Turn into task" fills the field for the
// person to finish; "Use <account>" starts the task again at once, opens it
// where the old one was, and archives the old one.
$effect(() => {
  const what = handOffs.waiting;
  if (!what) return;
  untrack(() => {
    handOffs.waiting = null;
    void take(what);
  });
});

async function take(what: HandOff): Promise<void> {
  composer.take(what);
  if (!what.replaces) return openField();
  const id = await composer.start();
  if (id === null) return openField();
  composer.started = null;
  openTask(workspace, id);
  await sessions.close(what.replaces).catch(() => {});
}

$effect(() => {
  for (const role of sessions.roles.values()) if (role.kind === "coordinator") boards.watch(role.task);
});

$effect(() => {
  const next = all;
  untrack(() => columns.update(next));
});

// A card that moves (to another column, or up when one above goes) glides
// there from where it was, and a new one rises in; nothing jumps. Measured
// before Svelte redraws the columns, moved after; not on the first draw.
const cardNodes = () =>
  new Map(
    [...document.querySelectorAll<HTMLElement>("section[data-column] [data-card]")].map((node) => [
      node.dataset.card ?? "",
      node,
    ]),
  );
const drawnNow = () => COLUMNS.map((column) => columns.drawn(column.key));
let drawnOnce = false;
let before: Map<string, Place> | null = null;
$effect.pre(() => {
  drawnNow();
  untrack(() => {
    before = drawnOnce ? measure(cardNodes()) : null;
    drawnOnce = true;
  });
});
$effect(() => {
  drawnNow();
  untrack(() => {
    if (before) glide(cardNodes(), before);
    before = null;
  });
});

// While a sheet is open the cards under it stay put; closing it tidies.
$effect(() => {
  const sheet = workspace.place.sheet !== null;
  untrack(() => tidied(columns.hold("sheet", sheet)));
});

$effect(tickClock);

// Kept and discarded tasks go to Earlier tasks on their own once they are old
// enough, and the oldest finished ones when Finished holds too many (Settings > Agents); one that comes to need the
// person again comes back. Never the open one or one drawn elsewhere.
const archive = autoArchive(sessions);
$effect(() => {
  if (!project) return;
  const id = project.id;
  const finished = all
    .filter((c) => c.column === "finished" && columns.settled(c.id) === null)
    .map((c) => ({ id: c.id, at: finishedAt(sessions, c.id), decided: c.word === "kept" || c.word === "discarded" }));
  const rules = { afterHours: agentPrefs.archiveAfterHours, keep: agentPrefs.finishedKeep };
  const at = now;
  untrack(() => {
    archive.bringBack(id);
    for (const task of due(finished, rules, at))
      if (task !== open && known(sessions, task) && !archive.needed(task)) void archive.take(id, task);
  });
});

/** Puts archived tasks back on the board, each with its parts. */
function unarchive(ids: SessionId[]): void {
  for (const id of ids) for (const part of [id, ...sessions.workers(id)]) sessions.reopen(part);
  notice = null;
}

/** Archives every finished task at once, with one Undo. */
async function archiveFinished(): Promise<void> {
  const finished = all.filter((c) => c.column === "finished" && columns.settled(c.id) === null);
  await Promise.all(finished.map((c) => sessions.close(c.id).catch(() => {})));
  const ids = finished.map((c) => c.id).filter((id) => sessions.closed.has(id));
  if (ids.length === 0) return;
  const text = `Archived ${ids.length === 1 ? "1 task" : `${ids.length} tasks`}. They are in Earlier tasks.`;
  notice = { text, undo: () => unarchive(ids) };
  announce(text);
}

/** Says which cards a tidy moved, so a screen reader knows. */
function tidied(moved: CardData[]): void {
  if (moved.length === 1) announce(`"${moved[0]?.title}" moved to ${name(moved[0]?.column)}.`);
  else if (moved.length > 1) announce(`${moved.length} tasks moved to their columns.`);
}

// "While you were away" (H5): after ten minutes without the person, one
// line says what ended and what waits, and the board tidies.
const away = new Away();
let seen = Date.now();
const STATUS: Partial<Record<CardData["word"], string>> = { kept: "Done", discarded: "Done", stopped: "Stopped" };
const moment = () => ({
  done: all
    .filter((c) => c.column === "finished")
    .map((c) => ({ id: c.id, name: c.title, status: STATUS[c.word] ?? "Done" })),
  waiting: all.filter((c) => c.column === "needs").length,
});

function here(): void {
  const at = Date.now();
  const back = at - seen >= BREAK_MS;
  seen = at;
  away.here(at, moment());
  if (!back) return;
  if (away.line) notice = { text: away.line };
  away.dismiss();
  tidied(columns.tidy());
}

function left(): void {
  seen = Date.now();
  away.left(seen, moment());
}

function started(): void {
  const task = composer.started;
  const id = project?.id;
  if (!task || !id) return;
  notice = {
    text: `Started "${task.title}"`,
    open: () => {
      composer.open = false;
      openTask(workspace, task.id);
    },
    undo: async () => {
      await sessions.stop(task.id).catch(() => {});
      sessions.hide(id, task.id);
      notice = { text: `Stopped "${task.title}" and took it off the board.` };
    },
  };
}

function name(column: Column | undefined): string {
  return COLUMNS.find((c) => c.key === column)?.name ?? "";
}

function hold(what: "pointer" | "focus", on: boolean): void {
  tidied(columns.hold(what, on));
}

// The pointer is over the board while it is over any of the three columns:
// the shell's element that holds them tells when it leaves all of them.
function board(node: HTMLElement) {
  const holder = node.dataset.column === "needs" ? node.parentElement : null;
  if (!holder) return;
  const enter = () => hold("pointer", true);
  const leave = () => hold("pointer", false);
  holder.addEventListener("pointerenter", enter);
  holder.addEventListener("pointerleave", leave);
  return {
    destroy() {
      holder.removeEventListener("pointerenter", enter);
      holder.removeEventListener("pointerleave", leave);
    },
  };
}

function focusOut(event: FocusEvent): void {
  const column = event.currentTarget as HTMLElement;
  if (!(event.relatedTarget instanceof Node && column.contains(event.relatedTarget))) hold("focus", false);
}

function openCard(card: CardData): void {
  picked = card.id;
  afterPaint(() => {
    picked = null;
    openSheetOf(card);
  });
}

function openSheetOf(card: CardData): void {
  // A result to decide on opens on its review; anything else where the person left it.
  // A task whose parts did the work opens on the first part's review: that is where it is decided.
  if (card.needs === "review" || card.word === "check-failed") {
    const own = inbox.waiting.some((i) => i.session === card.id);
    const part = own ? undefined : inbox.waiting.find((i) => sessions.workers(card.id).includes(i.session))?.session;
    workspace.openSheet({ kind: "task", session: card.id, tab: "review", part });
  } else openTask(workspace, card.id);
}

function tabbable(column: Column, card: CardData, drawn: CardData[]): 0 | -1 {
  const current = active[column];
  if (current && drawn.some((c) => c.id === current)) return current === card.id ? 0 : -1;
  return drawn[0]?.id === card.id ? 0 : -1;
}

function key(event: KeyboardEvent, column: Column, card: CardData): void {
  if (isMenuKey(event)) {
    event.preventDefault();
    menu(event, card);
    return;
  }
  if (event.code !== "ArrowDown" && event.code !== "ArrowUp" && event.code !== "Home" && event.code !== "End") return;
  const drawn = columns.drawn(column);
  const at = drawn.findIndex((c) => c.id === card.id);
  const to =
    event.code === "Home"
      ? 0
      : event.code === "End"
        ? drawn.length - 1
        : Math.max(0, Math.min(drawn.length - 1, at + (event.code === "ArrowDown" ? 1 : -1)));
  const next = drawn[to];
  if (!next) return;
  event.preventDefault();
  active[column] = next.id;
  (event.currentTarget as HTMLElement)
    .closest("section")
    ?.querySelector<HTMLElement>(`[data-card="${CSS.escape(next.id)}"]`)
    ?.focus();
}

/** The card whose name is being edited in its place. */
let renaming = $state<SessionId | null>(null);

async function rename(card: CardData, title: string): Promise<void> {
  try {
    await sessions.rename(card.id, title);
  } catch (err) {
    notice = { text: `Could not rename "${card.title}": ${err instanceof Error ? err.message : String(err)}` };
  }
}

/** The name field is gone: back to the card when the person stayed on the board. */
function renamed(id: SessionId, back: boolean): void {
  renaming = null;
  if (back) void tick().then(() => document.querySelector<HTMLElement>(`[data-card="${CSS.escape(id)}"]`)?.focus());
}

function menu(at: MenuAnchor, card: CardData): void {
  const info = sessions.byId.get(card.id);
  const busy = info ? isBusy(info.status) || info.status.state === "queued" : false;
  openContextMenu(at, [
    { label: "Open", run: () => openCard(card) },
    { label: "Rename", run: () => (renaming = card.id) },
    busy && { label: "Stop", run: () => sessions.stop(card.id) },
    !busy && {
      label: "Archive",
      run: async () => {
        await sessions.close(card.id);
        const text = `Archived "${card.title}". It is in Earlier tasks.`;
        notice = { text, undo: () => unarchive([card.id]) };
        announce(text);
      },
    },
  ]);
}
</script>

<svelte:window onkeydown={here} onpointerdown={here} onfocus={here} onblur={left} />
<svelte:document onvisibilitychange={() => (document.visibilityState === "hidden" ? left() : here())} />

{#each COLUMNS as column, i (column.key)}
  {@const drawn = columns.drawn(column.key)}
  {@const count = column.key === "needs" ? needsCount : columns.count(column.key)}
  <section
    class="column"
    class:first={i === 0}
    aria-labelledby="column-{column.key}"
    data-column={column.key}
    use:board
    onfocusin={() => hold("focus", true)}
    onfocusout={focusOut}
  >
    <header class="head">
      <h2 id="column-{column.key}">{column.name}</h2>
      {#if count > 0}<span class="count">{count}</span>{/if}
      {#if column.key === "working" && capacity}<span class="agents">{agentsLine(capacity)}</span>{/if}
      {#if column.key === "finished" && count > 0}
        <button
          type="button"
          class="btn quiet sm archive"
          title="Take every finished task off the board; Earlier tasks keeps them"
          onclick={() => void archiveFinished()}>Archive all</button
        >
      {/if}
    </header>
    <div class="body" style:padding-bottom={i === 0 ? `calc(${composerHeight}px + var(--gap-island))` : undefined}>
      {#if i === 0}
        <!-- The project's own Claude settings wait for a decision: one line leads to the card, which opens here. -->
        {#if trustWaiting.waiting && !trustWaiting.shown}
          <div class="trust-line"><ProjectTrust line onreview={() => trustWaiting.open?.()} /></div>
        {/if}
        <ProjectTrust />
      {/if}
      {#each drawn as card (card.id)}
        {#if renaming === card.id}
          <Rename title={card.title} onsave={(title) => rename(card, title)} ondone={(back) => renamed(card.id, back)} />
        {:else}
        <Card
          {card}
          from={column.key}
          {compact}
          current={chosen === card.id}
          {now}
          tabindex={tabbable(column.key, card, drawn)}
          onopen={() => openCard(card)}
          onmenu={(event) => menu(event, card)}
          onkeydown={(event) => key(event, column.key, card)}
        />
        {/if}
      {:else}
        <p class="empty">{column.empty}</p>
      {/each}
      {#if column.key === "finished"}
        <button type="button" class="btn quiet sm earlier" onclick={() => workspace.openSheet({ kind: "earlier" })}>
          Earlier tasks
        </button>
      {/if}
    </div>
    {#if i === 0 && project}
      <ComposerField
        bind:this={field}
        {composer}
        {project}
        bind:height={composerHeight}
        {notice}
        onstarted={started}
        ondismiss={() => (notice = null)}
      />
    {/if}
  </section>
{/each}
{#if floating && project}
  <!-- Outside the columns, which lie inert under the sheet. -->
  <div class="shade" aria-hidden="true" onclick={() => (composer.open = false)}></div>
  <div class="floating" role="dialog" aria-modal="true" aria-label="New task">
    <ComposerField
      bind:this={floatField}
      {composer}
      {project}
      {notice}
      onstarted={started}
      ondismiss={() => (notice = null)}
    />
  </div>
{/if}

<style>
  /* The field over a sheet that hides the board: a dialog in the middle,
     growing upward from a third of the way up the window. */
  .shade {
    position: fixed;
    inset: 0;
    z-index: 50;
    background: var(--scrim);
  }
  .floating {
    position: fixed;
    bottom: 40vh;
    left: 50%;
    z-index: 51;
    width: min(calc(var(--sp-16) * 10), calc(100vw - var(--sp-8)));
    transform: translateX(-50%);
  }
  .column {
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .head {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--sp-2);
    min-height: var(--ctl-lg);
    padding: 0 var(--pad-panel);
  }
  h2 {
    margin: 0;
    font: var(--t-headline);
  }
  .count,
  .agents {
    color: var(--text-2);
    font: var(--t-small);
    font-variant-numeric: tabular-nums;
  }
  .agents,
  .archive {
    margin-left: auto;
  }
  .archive {
    margin-right: calc(-1 * var(--sp-2));
  }
  .body {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    gap: var(--gap-island);
    min-height: 0;
    overflow-y: auto;
    border-radius: var(--r-md);
    scrollbar-width: none;
  }
  .trust-line {
    padding: var(--sp-2) var(--pad-panel);
  }
  .empty {
    margin: 0;
    padding: var(--sp-2) var(--pad-panel);
    color: var(--text-2);
    font: var(--t-small);
  }
  .earlier {
    align-self: flex-start;
    margin-left: var(--sp-1);
  }
</style>
