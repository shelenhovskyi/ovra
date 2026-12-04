<script lang="ts">
// The list (docs/specs/redesign-list.md, track L): the pinned Coordinator
// row, a warm "Needs you" group, the other tasks in a stable order, and
// Earlier tasks and Settings at the foot. While the pointer is over the list
// or the keyboard is in it, no row moves (groups.ts `arrange`); kept and
// discarded tasks older than a day go to Earlier tasks on their own.
// Keys: Up and Down walk the rows, Home and End jump, Enter opens.
import { untrack } from "svelte";
import { autoArchive } from "../agents/archive.svelte";
import { agentPrefs } from "../agents/prefs.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { isBusy, isEnded } from "../agents/status";
import { approvalQueue } from "../approvals/queue.svelte";
import { taskBoards } from "../board/boards.svelte";
import { coordinatorBox } from "../coordinator/dock.svelte";
import { coordinatorThread, startedAgain } from "../coordinator/thread.svelte";
import { finishedAt, known } from "../home/archive";
import { type Card, cards, factsOf } from "../home/cards";
import { listCommands } from "../keys/commands";
import { formatShortcut, inBrowserTab, isApple, liveKeys } from "../keys/shortcut";
import { announce } from "../kit/announce.svelte";
import { clock, tickClock } from "../kit/clock.svelte";
import { type Place as Drawn, duration, easing, glide, measure } from "../kit/motion";
import type { SessionId } from "../lib/protocol";
import { type MenuAnchor, openContextMenu } from "../menu/context-menu.svelte";
import { liveNeeds } from "../needs/live.svelte";
import { provideSearchExtras } from "../palette/extras";
import type { Entry } from "../palette/sources";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { type Arrangement, arrange, keepSame, nest, type Place, placeOf, toEarlier } from "./groups";
import Row from "./Row.svelte";

let {
  coordinator = { text: "", fresh: false },
  rail = false,
}: {
  /** The Coordinator row's status line (`coordinator/thread.svelte.ts`); `fresh` marks new replies. */
  coordinator?: { text: string; fresh: boolean };
  /**
   * Folded to a narrow column while a task's changes are open (ListShell):
   * each row is its glyph, its name read out and in its tooltip; group
   * names wait until the list unfolds.
   */
  rail?: boolean;
} = $props();

const { transport, workspace } = useOvra();
const sessions = agentSessions(transport);
const approvals = approvalQueue(transport);
const boards = taskBoards(transport);
const waiting = liveNeeds(transport);
const apple = isApple();
/** The keys as they work here: in a browser tab, Mod+N belongs to the browser and Alt+N stands in. */
const hint = (keys: string) => formatShortcut(liveKeys(keys, inBrowserTab()), apple);

const project = $derived(workspace.project);
/** The cards last drawn, by task: a card that did not change keeps its object, and its row stays as it is. */
let drawn = new Map<SessionId, Card>();
const all = $derived.by(() => {
  const next = project ? keepSame(drawn, cards(factsOf(sessions, approvals, boards, project.id, waiting.list))) : [];
  drawn = new Map(next.map((c) => [c.id, c]));
  return next;
});
const byId = $derived(new Map(all.map((c) => [c.id, c])));
const selected = $derived(workspace.selected);
const now = $derived(clock.now);

/** The pointer is over the list, or the keyboard is in it: rows stay put. */
let pointer = $state(false);
let focus = $state(false);
const held = $derived(pointer || focus);
let last: Arrangement | null = null;
/** The open task (a part's task for a part): it keeps its place until the person leaves it. */
const openTask = $derived(
  selected === "coordinator"
    ? null
    : (all.find((c) => c.id === selected || c.parts.some((p) => p.id === selected))?.id ?? null),
);
/**
 * Focus holds the rows only when the keyboard brought it: a row clicked keeps the focus after the
 * pointer leaves, and holding then would keep a task that needs the person among the other tasks.
 */
function keyboard(target: EventTarget | null): boolean {
  try {
    return target instanceof HTMLElement && target.matches(":focus-visible");
  } catch {
    return true;
  }
}
/** Where the open task was when the person opened it, or when it first showed while open. */
let openPlace: Place | null = null;
const shown = $derived.by(() => {
  if (openPlace?.id !== openTask) openPlace = openTask ? placeOf(last, openTask) : null;
  const next = arrange(all, held ? last : null, openPlace);
  last = next;
  return next;
});
/** A task that follows another sits right under it, a step in. */
const followsOf = (id: SessionId) => byId.get(id)?.follows ?? null;
const nested = $derived(nest(shown, followsOf));
const under = $derived(nested.under);
const needs = $derived(nested.needs.flatMap((id) => byId.get(id) ?? []));
const other = $derived(nested.other.flatMap((id) => byId.get(id) ?? []));
/** The row Tab lands on: the open task or part when it is in the list, else none (the Coordinator row). */
const stop = $derived(
  selected !== "coordinator" && all.some((c) => c.id === selected || c.parts.some((p) => p.id === selected))
    ? selected
    : null,
);

$effect(() => {
  if (!project) return;
  sessions.show(project.id).catch(() => {});
});
$effect(tickClock);

// Kept and discarded tasks leave for Earlier tasks once they are a day old
// (Settings > Agents sets the hours), and a stopped task the Coordinator
// started again as a new one leaves at once; never the open one, never while
// the person is in the list. One that needs the person again comes back.
const archive = autoArchive(sessions);
const threads = coordinatorThread(transport);
$effect(() => {
  if (project) threads.watch(project.id);
});
$effect(() => {
  if (!project || held) return;
  const id = project.id;
  const again = startedAgain(threads.entries(id)).filter((task) => byId.has(task));
  const going = [...toEarlier(all, (task) => finishedAt(sessions, task), agentPrefs.archiveAfterHours, now), ...again];
  const open = selected;
  untrack(() => {
    archive.bringBack(id);
    for (const task of going)
      if (task !== open && known(sessions, task) && !archive.needed(task)) void archive.take(id, task);
  });
});

// Motion (owner chose "Calm", 2026-12-02): a row that changes place glides
// there, a new row rises in, and the open row's fill slides to the row it
// went to. Tasks keep their places while the person is in the list (`held`
// above); a part row can still come or go. Rows are measured only when the
// rows or the open one changed, not on every status update.
// The open row draws its own fill (Row.svelte), so it can never stand apart
// from its row; only while it slides does a copy travel between the two rows.
let body: HTMLElement | undefined = $state();
let ghost: HTMLElement | undefined = $state();
let sliding = $state(false);
let before = new Map<string, Drawn>();
type Box = { id: string; x: number; y: number; w: number; h: number };
/** The open row before the change: where the fill slides from. */
let from: Box | null = null;
let slides = 0;
const rowsOf = (box: HTMLElement) =>
  new Map([...box.querySelectorAll<HTMLElement>("[data-row]")].map((row) => [row.dataset.row ?? "", row]));
function openBox(): Box | null {
  const row = body?.querySelector<HTMLElement>('[data-row][aria-current="page"]');
  if (!row) return null;
  return { id: row.dataset.row ?? "", x: row.offsetLeft, y: row.offsetTop, w: row.offsetWidth, h: row.offsetHeight };
}
/** Slides a copy of the fill from the row left to the row opened; the opened row shows its own fill after. */
function slide(start: Box | null): void {
  const end = openBox();
  if (!start || !end || start.id === end.id || !ghost || typeof ghost.animate !== "function") return;
  const ms = duration("--dur-3");
  if (ms === 0) return;
  const at = (b: Box) => ({ transform: `translate(${b.x}px, ${b.y}px)`, width: `${b.w}px`, height: `${b.h}px` });
  const mine = ++slides;
  for (const old of ghost.getAnimations()) old.cancel();
  sliding = true;
  ghost
    .animate([at(start), at(end)], { duration: ms, easing: easing(), fill: "forwards" })
    .finished.catch(() => {})
    .finally(() => {
      if (mine === slides) sliding = false;
    });
}
const rowsKey = $derived(
  [selected, ...[...needs, "|", ...other].map((c) => (typeof c === "string" ? c : `${c.id}:${c.parts.length}`))].join(),
);
$effect.pre(() => {
  void rowsKey;
  if (!body) return;
  untrack(() => {
    before = measure(rowsOf(body as HTMLElement));
    from = openBox();
  });
});
$effect(() => {
  void rowsKey;
  const box = body;
  if (!box) return;
  untrack(() => {
    if (before.size > 0) glide(rowsOf(box), before);
    slide(from);
    from = null;
  });
});

function run(id: string): void {
  void listCommands()
    .find((c) => c.id === id)
    ?.run();
}

/** Up, Down, Home and End move between the rows; the foot is reached with Tab. */
function onkeydown(event: KeyboardEvent): void {
  if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.code)) return;
  const nav = event.currentTarget as HTMLElement;
  const rows = [...nav.querySelectorAll<HTMLElement>("[data-row]")];
  const at = rows.indexOf(document.activeElement as HTMLElement);
  const to =
    event.code === "Home"
      ? 0
      : event.code === "End"
        ? rows.length - 1
        : Math.max(0, Math.min(rows.length - 1, at + (event.code === "ArrowDown" ? 1 : -1)));
  event.preventDefault();
  rows[to]?.focus();
}

function open(id: SessionId): void {
  workspace.openTask(id);
}

/** A row's menu: open it, stop it while it works, take back its keep until that is committed, or put it in Earlier tasks. */
function menu(at: MenuAnchor, id: SessionId): void {
  const info = sessions.byId.get(id);
  const title = byId.get(id)?.title ?? "task";
  const busy = info ? isBusy(info.status) || info.status.state === "queued" : false;
  const kept = sessions.reviews.get(id);
  openContextMenu(at, [
    { label: "Open", run: () => open(id) },
    busy && { label: "Stop", run: () => sessions.stop(id) },
    kept?.state === "approved" &&
      kept.can_undo_keep && {
        label: "Undo keep",
        run: async () => {
          try {
            await transport.call({ method: "review.undo_keep", params: { id: kept.id } });
            announce(`Undone. "${title}" waits for your decision again.`);
          } catch (err) {
            announce(err instanceof Error ? err.message : String(err));
          }
        },
      },
    !busy && {
      label: "Archive",
      run: async () => {
        await sessions.close(id);
        if (workspace.selected === id) workspace.openCoordinator();
        announce(`Archived "${title}". It is in Earlier tasks.`);
      },
    },
  ]);
}

// "Search or run" finds the tasks by name, and hands the typed text to the
// Coordinator as a new task, or to the open task while it runs.
const box = coordinatorBox(transport);
$effect(() =>
  provideSearchExtras({
    entries: () =>
      all.map((card) => ({
        id: `task:${card.id}`,
        label: card.title,
        detail: card.needs ? "Needs you" : "Task",
        group: "Tasks",
        run: () => open(card.id),
      })),
    forText: (text) => {
      if (!text) return [];
      const rows: Entry[] = [
        { id: "ask:new", label: text, category: "New task", group: "Ask agent", run: () => startTyped(text) },
      ];
      const info = selected === "coordinator" ? undefined : sessions.byId.get(selected);
      if (info && !isEnded(info.status)) {
        const id = info.id;
        const title = info.title || "New task";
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

/** Starts `text` through the Coordinator at once; what the box held stays. A start that cannot go shows the box. */
async function startTyped(text: string): Promise<void> {
  const draft = box.composer.text;
  box.composer.take({ text, how: "coordinator" });
  // A new task by name: never an answer in its place.
  if ((await box.composer.start({ task: true })) === null) {
    workspace.openCoordinator();
    return;
  }
  box.composer.text = draft;
  announce(`Started "${text}"`);
}

/** Sends `text` to the open task: now while it waits, after this step while it works. */
async function sendTyped(id: SessionId, title: string, text: string): Promise<void> {
  try {
    if (sessions.byId.get(id)?.status.state === "idle") await sessions.send(id, text);
    else await sessions.queue(id, text);
    announce(`Sent to "${title}"`);
  } catch (err) {
    announce(`Could not send to "${title}": ${err instanceof Error ? err.message : String(err)}`);
  }
}
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<nav
  class="list"
  class:rail
  aria-label="Tasks"
  data-toasts-over
  onpointerenter={() => (pointer = true)}
  onpointerleave={() => (pointer = false)}
  onfocusin={(e) => (focus = keyboard(e.target))}
  onfocusout={(e) => (focus = (e.currentTarget as HTMLElement).contains(e.relatedTarget as Node | null))}
  {onkeydown}
>
  <div class="head">
    <button
      type="button"
      class="coordinator"
      data-row="coordinator"
      aria-current={selected === "coordinator" ? "page" : undefined}
      tabindex={stop === null ? 0 : -1}
      title="The Coordinator: tell it what to do ({hint('Mod+N')} from anywhere)"
      onclick={() => workspace.openCoordinator()}
    >
      <span class="badge"><Icon name="network" /></span>
      <span class="text">
        <span class="title">Coordinator</span>
        {#if coordinator.text}<span class="status" class:fresh={coordinator.fresh}>{coordinator.text}</span>{/if}
      </span>
    </button>
  </div>
  <div class="body" class:sliding bind:this={body}>
    <span class="ghost" bind:this={ghost} aria-hidden="true"></span>
    {#if needs.length > 0}
      <!-- No count here: the top bar's "Needs you · N" is the one count (ADR 0022), and it counts parts. -->
      <!-- Rows settle in place once decided; the heading goes at once when none of them waits any more. -->
      {#if needs.some((c) => c.needs !== null)}
        <h2 class="group warm"><Icon name="shield" small />Needs you</h2>
      {/if}
      {#each needs as card (card.id)}<Row
          {card}
          {selected}
          {now}
          {stop}
          under={under.has(card.id)}
          onopen={open}
          onmenu={menu}
        />{/each}
    {/if}
    {#if other.length > 0}
      <!-- No heading: the gap after Needs you sets the other tasks apart; nothing says when nothing waits. -->
      {#if needs.length > 0}<div class="gap" aria-hidden="true"></div>{/if}
      {#each other as card (card.id)}<Row
          {card}
          {selected}
          {now}
          {stop}
          under={under.has(card.id)}
          onopen={open}
          onmenu={menu}
        />{/each}
    {/if}
    {#if all.length === 0}
      <p class="empty">No tasks yet.</p>
    {/if}
  </div>
  <div class="foot" data-toasts-above>
    <button type="button" class="row" title={rail ? "Earlier tasks" : undefined} onclick={() => run("agents.history")}>
      <Icon name="clock" /><span class="grow">Earlier tasks</span>
    </button>
  </div>
</nav>

<style>
  .list {
    display: flex;
    flex-direction: column;
    min-width: 0;
    height: 100%;
    min-height: 0;
  }
  .head {
    flex: none;
    padding: var(--sp-2) var(--sp-2) 0;
  }
  .coordinator {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    width: 100%;
    padding: var(--sp-2) var(--sp-3);
    color: var(--text);
    text-align: start;
    background: var(--s2);
    border: 0;
    border-radius: var(--r-md);
    box-shadow: inset 0 0 0 1px var(--separator);
    cursor: pointer;
  }
  .coordinator:hover {
    background: var(--s3);
  }
  .coordinator[aria-current="page"] {
    background: var(--sel);
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .badge {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--ctl);
    height: var(--ctl);
    color: var(--accent);
    background: var(--accent-soft);
    border-radius: var(--r-pill);
  }
  .text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }
  .title {
    font: var(--t-headline);
  }
  .status {
    overflow: hidden;
    color: var(--text-2);
    font: var(--t-caption);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .status.fresh {
    color: var(--accent);
  }
  .body {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 2px;
    min-height: 0;
    padding: var(--sp-2);
    overflow: auto;
  }
  /* The open row's fill on its way from one row to the next, drawn under the
     rows; the row it goes to hides its own fill until it arrives. */
  .ghost {
    position: absolute;
    top: 0;
    left: 0;
    display: none;
    background: var(--sel);
    border-radius: var(--r-sm);
    pointer-events: none;
  }
  .sliding .ghost {
    display: block;
  }
  .body.sliding :global(.row[aria-current="page"]) {
    background: transparent;
  }
  /* A group's name stays at the top while its rows scroll under it. */
  .group {
    position: sticky;
    top: 0;
    z-index: 1;
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--sp-2);
    min-height: var(--row);
    margin: var(--sp-2) 0 0;
    padding: 0 var(--sp-3);
    color: var(--text-2);
    font: var(--t-caption);
    font-weight: 600;
    background: var(--s1);
  }
  .gap {
    flex: none;
    height: var(--sp-3);
  }
  .group.warm {
    color: var(--warn);
  }
  .empty {
    margin: var(--sp-3);
    color: var(--text-2);
    font: var(--t-small);
  }
  .foot {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: 2px;
    padding: var(--sp-2);
    box-shadow: inset 0 1px 0 var(--separator);
  }
  .foot .row {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    min-height: var(--row);
    padding: 0 var(--sp-3);
    color: var(--text);
    font: var(--t-small);
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  .foot .row:hover {
    background: var(--s2);
  }
  .foot :global(svg) {
    color: var(--text-2);
  }
  .grow {
    flex: 1;
  }
  /* Folded (rail): glyphs alone, centred; the words stay for screen readers and in each row's tooltip. */
  .rail .coordinator,
  .rail .foot .row,
  .rail :global(.row.row.row) {
    justify-content: center;
    padding-inline: var(--sp-1);
  }
  .rail .text,
  .rail .grow,
  .rail :global(.row .text),
  .rail :global(.row .name),
  .rail :global(.row .word) {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .rail .group,
  .rail .empty {
    display: none;
  }
  /* Forced colours drop the fill and the ring: the open Coordinator row keeps an outline in Highlight. */
  @media (forced-colors: active) {
    .ghost {
      display: none;
    }
    .coordinator {
      border: 1px solid CanvasText;
    }
    .coordinator[aria-current="page"]:not(:focus-visible) {
      /* Thin and inside, and not while focused: the focus ring is the 2 px ring outside. */
      outline: 1px solid Highlight;
      outline-offset: -1px;
    }
  }
</style>
