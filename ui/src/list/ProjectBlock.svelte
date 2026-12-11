<script lang="ts">
// One project's tasks in the panel beside the project rail
// (docs/specs/project-rail.md): the project's own panel shows them under its
// Coordinator row; a group's panel shows each of its projects under a small
// heading (its mark and its name) that opens the project. The rows are the
// list's as ever: Needs you first, a stable order, nothing moves while the
// person is in the list. Finished tasks are not drawn here: the block hands
// them to the panel's one "Done" block (`done`).
import { untrack } from "svelte";
import { autoArchive } from "../agents/archive.svelte";
import { agentPrefs } from "../agents/prefs.svelte";
import type { AgentSessions } from "../agents/sessions.svelte";
import { unreadReplies } from "../agents/unread.svelte";
import { coordinatorThread, startedAgain } from "../coordinator/thread.svelte";
import { finishedAt, known } from "../home/archive";
import type { Card } from "../home/cards";
import { type Place as Drawn, duration, easing, glide, measure } from "../kit/motion";
import type { Project, SessionId } from "../lib/protocol";
import type { MenuAnchor } from "../menu/context-menu.svelte";
import { liveNeeds } from "../needs/live.svelte";
import { needFor } from "../needs/queue";
import { lookQueue } from "../review/look-queue.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { projectTitle } from "../shell/open-projects.svelte";
import ProjectMark from "../shell/ProjectMark.svelte";
import { projectIcons } from "../shell/project-icon.svelte";
import AgentRows from "./AgentRows.svelte";
import { agentFold } from "./agent-fold.svelte";
import { type Arrangement, arrange, foldDone, nest, type Place, placeOf, toEarlier } from "./groups";
import LaterRows from "./LaterRows.svelte";
import NameField from "./NameField.svelte";
import Row from "./Row.svelte";
import { projectNames } from "./served.svelte";

let {
  project,
  all,
  sessions,
  held,
  now,
  stop,
  head = false,
  doneOpen,
  done = $bindable([]),
  onopen,
  onmenu,
  onpartmenu,
  onheadmenu,
  onproject,
  rail = false,
  renaming = false,
  readOnly = false,
  onrename,
  onstartrename,
  ondrag,
  over = false,
  find = "",
}: {
  project: Project;
  /** The project's tasks, as the list draws them. */
  all: Card[];
  sessions: AgentSessions;
  /** The pointer or the keyboard is in the list: rows stay put. */
  held: boolean;
  now: number;
  stop: SessionId | null;
  /** In a group's panel: the small heading that names the project and opens it. */
  head?: boolean;
  /** The panel's "Done" block is open: a done task opened from it stays there. */
  doneOpen: boolean;
  /** The finished tasks the panel's "Done" block shows, set by the block. */
  done?: Card[];
  onopen: (id: SessionId) => void;
  /** A task row's menu: what the task does as a whole. */
  onmenu: (at: MenuAnchor, id: SessionId) => void;
  /** An agent row's menu, under its task. */
  onpartmenu: (at: MenuAnchor, id: SessionId) => void;
  onheadmenu: (at: MenuAnchor) => void;
  /** The heading is pressed: the panel shows the project. */
  onproject?: () => void;
  /** The list is folded to its glyphs (List's `narrow`). */
  rail?: boolean;
  /** The heading's name is a field: the person renames the project. */
  renaming?: boolean;
  /** Agents only read it (ADR 0038): a muted name and a quiet eye, nothing more. */
  readOnly?: boolean;
  /** The new name, or null when it stays (docs/specs/project-groups.md). */
  onrename?: (name: string | null) => void;
  /** Double-click on the name. */
  onstartrename?: () => void;
  /** The heading is pressed: it may become a drag (`kit/press-drag.ts`); the list follows it. */
  ondrag?: (event: PointerEvent) => void;
  /** A dragged project would land here. */
  over?: boolean;
  /** The panel's filter words, marked in the rows. */
  find?: string;
} = $props();

const { transport, workspace } = useOvra();
const unread = unreadReplies(transport);
const looks = lookQueue(transport);
const names = projectNames(transport);
const selected = $derived(workspace.selected);
const needList = liveNeeds(transport);
/** Something of this agent waits for the person: it shows under its task even when the task is not open. */
const agentWaits = (id: SessionId) => needFor(needList.list, id) !== null;
/** A task with agents hung under it gets the chevron that folds them; none in the rail, where no branch shows. */
const foldOf = (card: Card) =>
  rail || card.parts.length === 0
    ? null
    : { open: !agentFold.isFolded(card.id), onfold: () => agentFold.toggle(card.id) };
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
const others = $derived(nested.other.flatMap((id) => byId.get(id) ?? []));
/**
 * Finished tasks go to the panel's "Done" block (owner, 2026-12-06 and the
 * rail design, 2026-12-11). While held, only the ones there before stay
 * there, so no row leaves under the pointer.
 */
let wasDone: Set<SessionId> = new Set();
const inDone = $derived.by(() => {
  // A done task opened from the open "Done" block stays there, highlighted
  // (owner, 2026-12-08); opened from elsewhere while it is shut, it stands
  // out as a row so the open task is always in sight.
  const stays = openTask !== null && doneOpen && wasDone.has(openTask);
  const open = stays ? null : openTask;
  const ids = new Set(
    foldDone(others, open, held ? wasDone : null, (id) => unread.replies(id) > 0 || looks.kindOf(id) !== null),
  );
  wasDone = ids;
  return ids;
});
const other = $derived(others.filter((c) => !inDone.has(c.id)));
$effect(() => {
  const list = others.filter((c) => inDone.has(c.id));
  untrack(() => {
    if (list.length !== done.length || list.some((c, i) => c !== done[i])) done = list;
  });
});

// A heading's mark looks for the project's own icon (docs/specs/project-icons.md), once a day at most.
$effect(() => {
  const id = project.id;
  untrack(() => void projectIcons().look(transport, id));
});

$effect(() => {
  sessions.show(project.id).catch(() => {});
});

// Finished tasks that need nothing leave for Older (Earlier tasks) once they
// are a day old (Settings > Agents sets the hours; groups.ts `toEarlier`),
// and a stopped task the Coordinator started again as a new one leaves at
// once; never the open one, never while the person is in the list. One that
// needs the person again comes back.
const threads = coordinatorThread(transport);
// svelte-ignore state_referenced_locally
const archive = autoArchive(sessions);
$effect(() => {
  threads.watch(project.id);
});
$effect(() => {
  if (held) return;
  const id = project.id;
  const again = startedAgain(threads.entries(id)).filter((task) => byId.has(task));
  const going = [
    ...toEarlier(
      all,
      (task) => finishedAt(sessions, task),
      agentPrefs.archiveAfterHours,
      now,
      (task) => unread.replies(task) > 0,
    ),
    ...again,
  ];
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
    doneOpen,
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

{#snippet branch(card: Card)}
  {#if !rail && card.parts.length > 0}<AgentRows
      task={card.id}
      parts={card.parts}
      like={card.word}
      waits={agentWaits}
      {selected}
      {onopen}
      onmenu={onpartmenu}
      {find}
      projectName={names.name.bind(names)}
    />{/if}
{/snippet}

<section class="block" class:over aria-label={head ? projectTitle(project) : undefined} data-project={project.id}>
  {#if head && renaming}
    <div class="head">
      <ProjectMark {project} small />
      <NameField value={project.name} label="Name of {project.name}" onsave={(name) => onrename?.(name)} />
    </div>
  {:else if head}
    <div class="head">
      <button
        type="button"
        class="who"
        data-row="project:{project.id}"
        tabindex="-1"
        title="Open {projectTitle(project)}"
        onclick={() => onproject?.()}
        ondblclick={() => onstartrename?.()}
        oncontextmenu={(event) => onheadmenu(event)}
        onkeydown={(event) => {
          if (event.code === "F2" && onstartrename) {
            event.preventDefault();
            onstartrename();
          }
        }}
        onpointerdown={(event) => ondrag?.(event)}
        ><ProjectMark {project} small /><span class="name" class:muted={readOnly}>{project.name}</span
        >{#if readOnly}<span class="ro" title="Read only: agents only read it"
            ><Icon name="eye" small /><span class="visually-hidden">, read only</span></span
          >{/if}</button
      >
    </div>
  {/if}
  <div class="rows" class:sliding bind:this={body}>
    <span class="ghost" bind:this={ghost} aria-hidden="true"></span>
    {#each [...needs, ...other] as card (card.id)}<Row
        {card}
        {selected}
        {now}
        {stop}
        under={under.has(card.id)}
        replies={unread.replies(card.id)}
        look={looks.kindOf(card.id)}
        onlook={(id) => looks.look(id)}
        {onopen}
        {onmenu}
        fold={foldOf(card)}
        {find}
      />{#if card.from && !rail}{@const from = card.from}<button
          type="button"
          class="from"
          data-row="from:{card.id}"
          tabindex="-1"
          title="Started for “{from.title}” in {from.project}"
          onclick={() => onopen(from.lead)}>from {from.project} · {from.title}</button
        >{/if}{@render branch(card)}{/each}
    <!-- What is kept for later, under the tasks; never folded to glyphs. -->
    {#if !rail}<LaterRows project={project.id} />{/if}
  </div>
</section>

<style>
  .block {
    display: flex;
    flex: none;
    flex-direction: column;
  }
  .block:has(.head):not(:first-child) {
    margin-top: var(--sp-3);
  }
  .block.over {
    box-shadow: inset 0 0 0 2px var(--accent);
    border-radius: var(--r-sm);
  }
  .head {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    padding: 0 var(--sp-2);
  }
  /* A project's heading in a group: small and grey, a place, not a task. */
  .who {
    display: flex;
    flex: 1;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
    min-height: var(--ctl-sm, 28px);
    padding: 0 var(--sp-1);
    color: var(--text-2);
    font: var(--t-caption);
    font-weight: 600;
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  .who:hover {
    color: var(--text);
    background: var(--hover);
  }
  .name {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .name.muted {
    color: var(--text-3);
  }
  .ro {
    display: inline-flex;
    flex: none;
    color: var(--text-3, var(--text-2));
  }
  /* A task started for another project's task (owner's design, R6): where it came from, a press away. */
  .from {
    /* Lined up with the row's title: past its glyph (Row.svelte's --glyph). */
    --glyph: 14px;
    margin: 0 0 var(--sp-1) calc(var(--sp-3) * 2 + var(--glyph));
    padding: 0 var(--sp-2);
    overflow: hidden;
    color: var(--text-2);
    font: var(--t-caption);
    text-align: start;
    white-space: nowrap;
    text-overflow: ellipsis;
    background: transparent;
    border: 0;
    border-radius: var(--r-xs);
    cursor: pointer;
  }
  .from:hover {
    color: var(--text);
    background: var(--hover);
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
  @media (forced-colors: active) {
    .ghost {
      display: none;
    }
  }
</style>
