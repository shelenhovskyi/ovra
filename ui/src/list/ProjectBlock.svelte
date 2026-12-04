<script lang="ts">
// One open project's tasks in the list (docs/specs/several-projects.md): with
// several projects open, a head (its two-letter mark, its name, a fold and a
// More menu) above the rows; folded, the head alone with one glyph for its
// most urgent task. The rows themselves are the list's as ever: Needs you
// first, a stable order, nothing moves while the person is in the list.
import { untrack } from "svelte";
import { autoArchive } from "../agents/archive.svelte";
import { agentPrefs } from "../agents/prefs.svelte";
import type { AgentSessions } from "../agents/sessions.svelte";
import { coordinatorThread, startedAgain } from "../coordinator/thread.svelte";
import { finishedAt, known } from "../home/archive";
import type { Card } from "../home/cards";
import { type Place as Drawn, duration, easing, glide, measure } from "../kit/motion";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD, WORD_GLYPH } from "../kit/status";
import type { Project, SessionId } from "../lib/protocol";
import type { MenuAnchor } from "../menu/context-menu.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import ProjectMark from "../shell/ProjectMark.svelte";
import { type Arrangement, arrange, nest, type Place, placeOf, toEarlier } from "./groups";
import Row from "./Row.svelte";
import { urgent } from "./urgent";

let {
  project,
  all,
  sessions,
  held,
  now,
  stop,
  head,
  folded,
  onopen,
  onmenu,
  onfold,
  onheadmenu,
  coordinator = null,
  oncoordinator,
}: {
  project: Project;
  /** The project's tasks, as the list draws them. */
  all: Card[];
  sessions: AgentSessions;
  /** The pointer or the keyboard is in the list: rows stay put. */
  held: boolean;
  now: number;
  stop: SessionId | null;
  /** Several projects are open: the block shows its head. */
  head: boolean;
  folded: boolean;
  onopen: (id: SessionId) => void;
  onmenu: (at: MenuAnchor, id: SessionId) => void;
  onfold: () => void;
  onheadmenu: (at: MenuAnchor) => void;
  /**
   * With several projects open, each block has its own Coordinator row, first
   * (owner, 2026-12-04: Coordinators stay one per project). `open`: it is the
   * page in the centre; `text`: its status line, for the window's project.
   */
  coordinator?: { open: boolean; text: string; fresh: boolean; title: string } | null;
  oncoordinator?: () => void;
} = $props();

const { transport, workspace } = useOvra();
const selected = $derived(workspace.selected);
const byId = $derived(new Map(all.map((c) => [c.id, c])));

let last: Arrangement | null = null;
/** The open task (a part's task for a part): it keeps its place until the person leaves it. */
const openTask = $derived(
  selected === "coordinator"
    ? null
    : (all.find((c) => c.id === selected || c.parts.some((p) => p.id === selected))?.id ?? null),
);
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
/** The folded block's one glyph: its most urgent task's. */
const top = $derived(urgent(all));

$effect(() => {
  sessions.show(project.id).catch(() => {});
});

// Kept and discarded tasks leave for Earlier tasks once they are a day old
// (Settings > Agents sets the hours), and a stopped task the Coordinator
// started again as a new one leaves at once; never the open one, never while
// the person is in the list. One that needs the person again comes back.
// svelte-ignore state_referenced_locally
const archive = autoArchive(sessions);
const threads = coordinatorThread(transport);
$effect(() => {
  threads.watch(project.id);
});
$effect(() => {
  if (held) return;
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
// there and a new row rises in. Rows are measured only when the rows or the
// open one changed. The open row draws its own fill (Row.svelte), so it can
// never stand apart from its row; only while it slides does a copy travel
// between the two rows.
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
  [
    selected,
    folded,
    ...[...needs, "|", ...other].map((c) => (typeof c === "string" ? c : `${c.id}:${c.parts.length}`)),
  ].join(),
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
</script>

<section class="block" class:boxed={head} aria-label={head ? project.name : undefined} data-project={project.id}>
  {#if head}
    <div class="head">
      <button
        type="button"
        class="fold"
        aria-expanded={!folded}
        title={project.name}
        onclick={onfold}
        oncontextmenu={(event) => onheadmenu(event)}
      >
        <ProjectMark {project} />
        <span class="name">{project.name}</span>
        {#if folded && top}
          {@const g = WORD_GLYPH[top]}
          <span class="glyph" title={WORD[top]}><StatusGlyph kind={g.kind} still={g.still} /></span>
          <span class="visually-hidden">{WORD[top]}</span>
        {/if}
        <span class="chevron" aria-hidden="true"><Icon name="chevron" small /></span>
      </button>
      <button type="button" class="more" aria-label="More for {project.name}" title="More" onclick={(event) => onheadmenu(event)}
        ><Icon name="more" small /></button
      >
    </div>
  {/if}
  {#if !folded || !head}
    <div class="rows" class:sliding bind:this={body}>
      <span class="ghost" bind:this={ghost} aria-hidden="true"></span>
      {#if head && coordinator}
        <button
          type="button"
          class="row co"
          data-row="coordinator:{project.id}"
          aria-current={coordinator.open ? "page" : undefined}
          tabindex={coordinator.open || (stop === null && workspace.project?.id === project.id) ? 0 : -1}
          title={coordinator.title}
          onclick={() => oncoordinator?.()}
        >
          <span class="co-icon" aria-hidden="true"><Icon name="network" small /></span>
          <span class="text">
            <span class="title">Coordinator</span>
            {#if coordinator.text}<span class="status" class:fresh={coordinator.fresh}>{coordinator.text}</span>{/if}
          </span>
        </button>
      {/if}
      {#if needs.length > 0}
        <!-- No count here: the top bar's "Needs you · N" is the one count (ADR 0022), and it counts parts. -->
        <!-- With several projects the warm rows say it in each block; the heading stays for one project. -->
        {#if !head && needs.some((c) => c.needs !== null)}
          <h2 class="group warm"><Icon name="shield" small />Needs you</h2>
        {/if}
        {#each needs as card (card.id)}<Row
            {card}
            {selected}
            {now}
            {stop}
            under={under.has(card.id)}
            {onopen}
            {onmenu}
          />{/each}
      {/if}
      {#if other.length > 0}
        {#if needs.length > 0}<div class="gap" aria-hidden="true"></div>{/if}
        {#each other as card (card.id)}<Row
            {card}
            {selected}
            {now}
            {stop}
            under={under.has(card.id)}
            {onopen}
            {onmenu}
          />{/each}
      {/if}
      {#if all.length === 0}
        <p class="empty">No tasks yet.</p>
      {/if}
    </div>
  {/if}
</section>

<style>
  /* A block's Coordinator row: a row like a task's, its icon where a task's glyph stands. */
  .co {
    position: relative;
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--sp-3);
    width: 100%;
    min-height: var(--row);
    padding: var(--sp-1) var(--sp-3);
    color: var(--text);
    font: var(--t-small);
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  .co:hover {
    background: var(--s3);
  }
  .co[aria-current="page"],
  .co[aria-current="page"]:hover {
    background: var(--sel);
  }
  .co-icon {
    display: grid;
    flex: none;
    place-items: center;
    width: 14px;
    color: var(--accent);
  }
  .co .text {
    display: flex;
    flex: 1;
    gap: var(--sp-2);
    align-items: baseline;
    min-width: 0;
  }
  .co .title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font: var(--t-body);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .co .status {
    flex: none;
    max-width: 50%;
    overflow: hidden;
    color: var(--text-2);
    font: var(--t-caption);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .co .status.fresh {
    color: var(--accent);
  }
  @media (forced-colors: active) {
    .co[aria-current="page"]:not(:focus-visible) {
      outline: 1px solid Highlight;
      outline-offset: -1px;
    }
  }
  .block {
    display: flex;
    flex: none;
    flex-direction: column;
  }
  .block.boxed:not(:first-child) {
    margin-top: var(--sp-2);
  }
  .block.boxed {
    padding: 2px;
    background: var(--s2);
    border-radius: var(--r-md);
    box-shadow: inset 0 0 0 1px var(--separator);
  }
  .head {
    display: flex;
    align-items: center;
    gap: 2px;
  }
  .fold {
    display: flex;
    flex: 1;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
    min-height: var(--row);
    padding: 0 var(--sp-2);
    color: var(--text);
    font: var(--t-small);
    font-weight: 600;
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  .fold:hover,
  .more:hover {
    background: var(--s3);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .glyph {
    display: inline-flex;
    flex: none;
  }
  .chevron {
    display: inline-flex;
    flex: none;
    color: var(--text-2);
    transition: transform var(--dur-2, 0.15s) var(--ease-out, ease);
  }
  .fold[aria-expanded="false"] .chevron {
    transform: rotate(-90deg);
  }
  .more {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--row);
    height: var(--row);
    color: var(--text-2);
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
    opacity: 0;
  }
  .head:hover .more,
  .more:focus-visible {
    opacity: 1;
  }
  .rows {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 2px;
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
  .rows.sliding :global(.row[aria-current="page"]) {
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
  .group.warm {
    color: var(--warn);
  }
  .gap {
    flex: none;
    height: var(--sp-3);
  }
  .empty {
    margin: var(--sp-3);
    color: var(--text-2);
    font: var(--t-small);
  }
  @media (forced-colors: active) {
    .ghost {
      display: none;
    }
    .block.boxed {
      border: 1px solid CanvasText;
    }
  }
</style>
