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
import { repliesWords, unreadReplies } from "../agents/unread.svelte";
import { coordinatorThread, openProposals, type RowStatus, startedAgain } from "../coordinator/thread.svelte";
import { finishedAt, known } from "../home/archive";
import type { Card } from "../home/cards";
import { formatShortcut, inBrowserTab, isApple } from "../keys/shortcut";
import { type Place as Drawn, duration, easing, glide, measure } from "../kit/motion";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD, WORD_GLYPH } from "../kit/status";
import type { Project, SessionId } from "../lib/protocol";
import type { MenuAnchor } from "../menu/context-menu.svelte";
import { liveNeeds } from "../needs/live.svelte";
import { projectOfNeed } from "../needs/project";
import { needFor } from "../needs/queue";
import { lookQueue } from "../review/look-queue.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { openProjects, projectTitle } from "../shell/open-projects.svelte";
import ProjectMark from "../shell/ProjectMark.svelte";
import { projectIcons } from "../shell/project-icon.svelte";
import { shortPath } from "../tree/start";
import AgentRows from "./AgentRows.svelte";
import { agentFold } from "./agent-fold.svelte";
import { doneRows } from "./done-rows.svelte";
import { carriesProject, dragProject, droppedProject } from "./drag";
import { folderOf } from "./folder";
import { type Arrangement, arrange, foldDone, nest, type Place, placeOf, toEarlier } from "./groups";
import LaterRows from "./LaterRows.svelte";
import { later, laterFold } from "./later.svelte";
import NameField from "./NameField.svelte";
import { quiet as isQuiet } from "./quiet";
import Row from "./Row.svelte";
import { rowKeys } from "./row-keys";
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
  onpartmenu,
  onfold,
  onheadmenu,
  coordinator = null,
  oncoordinator,
  rail = false,
  renaming = false,
  readOnly = false,
  grouped = false,
  onrename,
  onstartrename,
  ondrag,
  ondropon,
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
  /** A task row's menu: what the task does as a whole. */
  onmenu: (at: MenuAnchor, id: SessionId) => void;
  /** An agent row's menu, under its task. */
  onpartmenu: (at: MenuAnchor, id: SessionId) => void;
  onfold: () => void;
  onheadmenu: (at: MenuAnchor) => void;
  /**
   * With several projects open, each block has its own Coordinator row, first
   * (owner, 2026-12-04: Coordinators stay one per project). `open`: it is the
   * page in the centre; `text`: its status line and `replies` its unread replies (every project's).
   */
  coordinator?: (RowStatus & { open: boolean; title: string }) | null;
  oncoordinator?: () => void;
  /** The list is folded to its glyphs (List's `rail`). */
  rail?: boolean;
  /** The head's name is a field: the person renames the project. */
  renaming?: boolean;
  /** Agents only read it (ADR 0038): a muted name and a quiet eye, nothing more. */
  readOnly?: boolean;
  /** It sits in a group: its folder line would only repeat the group's heading. */
  grouped?: boolean;
  /** The new name, or null when it stays (docs/specs/project-groups.md). */
  onrename?: (name: string | null) => void;
  /** Double-click on the name. */
  onstartrename?: () => void;
  /** The head is dragged (its id), or the drag ended (null). */
  ondrag?: (id: string | null) => void;
  /** A dragged project was dropped on this block. */
  ondropon?: (id: string) => void;
} = $props();

let over = $state(false);

const { transport, workspace } = useOvra();
/** The Coordinator's unread replies in words (tooltip, screen readers): a dot on the mark says it; none while its page is open. */
const replies = $derived(coordinator && !coordinator.open ? repliesWords(coordinator.replies) : "");
const unread = unreadReplies(transport);
/** What the project keeps for later (docs/specs/later.md): a fold under its tasks. */
const laterCount = $derived(later(transport).items(project.id).length);
const looks = lookQueue(transport);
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
 * Finished tasks fold into one "N done" row under the others (owner,
 * 2026-12-06, variant A); the person opens it in place. While held, only the
 * ones folded before stay folded, so no row leaves under the pointer.
 */
const doneOpen = $derived(doneRows.isOpen(project.id));
let wasFolded: Set<SessionId> = new Set();
const inDone = $derived.by(() => {
  // A done task opened from under the open fold stays there, highlighted
  // (owner, 2026-12-08); opened from elsewhere while the fold is shut, it
  // stands out as a row so the open task is always in sight.
  const stays = openTask !== null && doneOpen && wasFolded.has(openTask);
  const open = stays ? null : openTask;
  const ids = new Set(
    foldDone(others, open, held ? wasFolded : null, (id) => unread.replies(id) > 0 || looks.kindOf(id) !== null),
  );
  wasFolded = ids;
  return ids;
});
const other = $derived(others.filter((c) => !inDone.has(c.id)));
/** Mod+1…9 for the block that holds the open page (row-keys.ts): its tooltips say each row's. */
const numbered = $derived(workspace.project?.id === project.id);
const order = $derived(numbered ? [...needs, ...other].map((c) => c.id) : []);
function keysOf(n: number): string | undefined {
  return n >= 1 && n <= 9 ? formatShortcut(`${rowKeys(inBrowserTab())}${n}`, isApple()) : undefined;
}
const done = $derived(others.filter((c) => inDone.has(c.id)));
/** The head's tooltip: what a press does and its key, where the project lives, its unread replies; a line each. */
const coordinatorTip = $derived(
  [
    `Open the ${projectTitle(project)} Coordinator${numbered ? ` · ${keysOf(1)}` : ""}`,
    shortPath(project.root),
    replies,
  ]
    .filter(Boolean)
    .join("\n"),
);
/** The folded block's one glyph: its most urgent task's. */
const top = $derived(urgent(all));
/**
 * Changes a done task kept in the project's folder and nobody committed yet
 * (the keep can still be undone): the work is not over, so the block never
 * draws as a quiet line that reads "long finished" (owner, 2026-12-08).
 */
const keptUncommitted = $derived(
  done.some((c) => [c.id, ...c.parts.map((p) => p.id)].some((id) => sessions.reviews.get(id)?.can_undo_keep)),
);
/**
 * Nothing goes on here (owner, 2026-12-08, variant A): no task works or
 * waits, the Coordinator has nothing new, and the finished ones are folded.
 * The block draws as one quiet line where it stands, and grows back into its
 * card the moment work appears. One rule (`quiet.ts`) over the window's one
 * sources: the Needs you list, the core's unread count, the rule for "at work".
 */
const threads = coordinatorThread(transport);
const quiet = $derived(
  isQuiet({
    head,
    rows: needs.length + other.length,
    foldOpen: (done.length > 0 && doneOpen) || (laterCount > 0 && laterFold.isOpen(project.id)),
    waits:
      needList.list.filter((n) => projectOfNeed(transport, n) === project.id).length +
      openProposals(threads.entries(project.id)).length,
    unread: threads.unread(project.id),
    sessions: sessions.shown(project.id).map((s) => ({ ...s, setupFailed: sessions.setupFailed(s.id) })),
    answering: threads.answering(project.id).length > 0,
    draft: Boolean(threads.drafts.get(project.id)?.trim()),
    keptUncommitted,
  }),
);

// Line and card change size together: the block's height eases from one to
// the other, so the blocks under it slide instead of jumping.
let block: HTMLElement | undefined = $state();
let tall = 0;
// A block's mark looks for the project's own icon (docs/specs/project-icons.md), once a day at most.
$effect(() => {
  if (!head) return;
  const id = project.id;
  untrack(() => void projectIcons().look(transport, id));
});

$effect.pre(() => {
  void quiet;
  untrack(() => {
    tall = block?.offsetHeight ?? 0;
  });
});
$effect(() => {
  void quiet;
  const box = block;
  untrack(() => {
    const ms = duration("--dur-3");
    const to = box?.offsetHeight ?? 0;
    if (!box || ms === 0 || tall === 0 || Math.abs(to - tall) < 2 || typeof box.animate !== "function") return;
    box.style.overflow = "clip";
    box
      .animate([{ height: `${tall}px` }, { height: `${to}px` }], { duration: ms, easing: easing() })
      .finished.catch(() => {})
      .finally(() => box.style.removeProperty("overflow"));
  });
});

$effect(() => {
  sessions.show(project.id).catch(() => {});
});

// Finished tasks that need nothing leave for Earlier tasks once they are a
// day old (Settings > Agents sets the hours; groups.ts `toEarlier`), and a stopped task the Coordinator
// started again as a new one leaves at once; never the open one, never while
// the person is in the list. One that needs the person again comes back.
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
    folded,
    doneOpen,
    ...[...needs, "|", ...other, "|", ...done].map((c) => (typeof c === "string" ? c : `${c.id}:${c.parts.length}`)),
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
    />{/if}
{/snippet}

<section
  class="block"
  class:boxed={head}
  class:quiet
  class:over
  style:--hue={openProjects().hue(project.id)}
  bind:this={block} aria-label={head ? projectTitle(project) : undefined} data-project={project.id}
  ondragover={(event) => {
    if (!head || !ondropon || !carriesProject(event)) return;
    event.preventDefault();
    over = true;
  }}
  ondragleave={() => (over = false)}
  ondrop={(event) => {
    over = false;
    const id = droppedProject(event);
    if (!id || !ondropon) return;
    event.preventDefault();
    event.stopPropagation();
    if (id !== project.id) ondropon(id);
  }}>
  {#if head && renaming}
    <div class="head renaming">
      <span class="badge"><ProjectMark {project} /></span>
      <NameField value={project.name} label="Name of {project.name}" onsave={(name) => onrename?.(name)} />
    </div>
  {:else if head}
    <div class="head">
      <!-- The head is the project's Coordinator (owner, 2026-12-04, variant 3): its name, "Coordinator" under it. -->
      <button
        type="button"
        class="who"
        data-row="coordinator:{project.id}"
        aria-current={coordinator?.open ? "page" : undefined}
        tabindex={coordinator?.open || (stop === null && workspace.project?.id === project.id) ? 0 : -1}
        title={coordinatorTip}
        onclick={() => oncoordinator?.()}
        ondblclick={() => onstartrename?.()}
        oncontextmenu={(event) => onheadmenu(event)}
        onkeydown={(event) => {
          if (event.code === "F2" && onstartrename) {
            event.preventDefault();
            onstartrename();
          }
        }}
        draggable={ondrag ? "true" : undefined}
        ondragstart={(event) => {
          dragProject(event, project.id);
          ondrag?.(project.id);
        }}
        ondragend={() => ondrag?.(null)}
      >
        <!-- No Coordinator icon on the mark (owner, 2026-12-11): every head opens its Coordinator, the tooltip says so. -->
        <span class="badge"><ProjectMark {project} />{#if replies}<span class="new"></span>{/if}</span>
        <span class="two">
          <!-- The eye stands after the name, outside its ellipsis: a long name never hides it. -->
          <span class="line"
            ><span class="name" class:muted={readOnly}>{project.name}</span>{#if readOnly}<span
                class="ro"
                title="Read only: agents only read it"
                ><Icon name="eye" small /><span class="visually-hidden">, read only</span></span
              >{/if}</span
          >{#if replies}<span class="visually-hidden">, {replies}</span>{/if}
          <!-- Where it lives: the folder it sits in (owner, 2026-12-07, variant A, the name only), left out
               in a group, whose heading already says it (owner, 2026-12-11); "Coordinator" is the tooltip. -->
          {#if !grouped || coordinator?.text}<span class="sub"
              >{#if !grouped}{folderOf(project.root)}{/if}{#if coordinator?.text}<span
                  class="status"
                  class:fresh={coordinator.fresh}>{`${grouped ? "" : " · "}${coordinator.text}`}</span
                >{/if}</span
            >{/if}
        </span>
        {#if folded && top && !quiet}<span class="visually-hidden">{WORD[top]}</span>{/if}
      </button>
      <!-- More shows over the name's end under the pointer or focus and keeps no room of its own, so the name runs to the ring or the chevron (owner, 2026-12-06). -->
      <span class="end">
        <!-- The folded block's glyph stands in the end, so More shows before it and never over it. -->
        {#if folded && top && !quiet}
          {@const g = WORD_GLYPH[top]}
          <span class="glyph" title={WORD[top]} aria-hidden="true"><StatusGlyph kind={g.kind} still={g.still} /></span>
        {/if}
        <button
          type="button"
          class="more"
          aria-label="More for {project.name}"
          title="More"
          onclick={(event) => onheadmenu(event)}><Icon name="more" small /></button
        >
        {#if quiet && laterCount > 0}<button
            type="button"
            class="later"
            title="Show {laterCount} kept for later"
            onclick={() => laterFold.toggle(project.id)}>{laterCount} later</button
          >{/if}
        {#if quiet && done.length > 0}<button
            type="button"
            class="later"
            title="Show {done.length} done"
            onclick={() => doneRows.toggle(project.id)}>{done.length} done</button
          >{/if}
        <button
          type="button"
          class="fold"
          aria-expanded={!folded}
          tabindex={quiet ? -1 : undefined}
          aria-label="{folded ? 'Unfold' : 'Fold'} {project.name}"
          title={folded ? "Unfold" : "Fold"}
          onclick={onfold}><span class="chevron" aria-hidden="true"><Icon name="chevron" small /></span></button
        >
      </span>
    </div>
  {/if}
  {#if !folded || !head}
    <div class="rows" class:sliding bind:this={body}>
      <span class="ghost" bind:this={ghost} aria-hidden="true"></span>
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
            replies={unread.replies(card.id)}
            look={looks.kindOf(card.id)}
            onlook={(id) => looks.look(id)}
            {onopen}
            {onmenu}
            fold={foldOf(card)}
            keys={order.includes(card.id) ? keysOf(order.indexOf(card.id) + 2) : undefined}
          />{@render branch(card)}{/each}
      {/if}
      {#if other.length > 0}
        <!-- With one project the gap closes the Needs you group under its heading; a block has no heading, so its rows run on. -->
        {#if needs.length > 0 && !head}<div class="gap" aria-hidden="true"></div>{/if}
        {#each other as card (card.id)}<Row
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
            keys={order.includes(card.id) ? keysOf(order.indexOf(card.id) + 2) : undefined}
          />{@render branch(card)}{/each}
      {/if}
      <!-- What is kept for later, under the tasks and above "N done"; never in the rail or a quiet line. -->
      {#if !rail && !quiet}<LaterRows project={project.id} />{/if}
      <!-- A quiet line says its done tasks at its end (.later): no fold row under it. -->
      {#if done.length > 0 && !quiet}
        <button
          type="button"
          class="done"
          data-row="done:{project.id}"
          tabindex="-1"
          aria-expanded={doneOpen}
          title={rail ? `${doneOpen ? "Hide" : "Show"} ${done.length} done` : undefined}
          onclick={() => doneRows.toggle(project.id)}
          ><!-- Folded to glyphs, a lone chevron said nothing (owner, 2026-12-07): the rail shows how many are done instead. -->{#if rail}<span
              class="num"
              aria-hidden="true">{done.length}</span
            >{:else}<span class="chevron" aria-hidden="true"><Icon name="chevron" small /></span>{/if}<span class="count"
            >{done.length} done</span
          ></button
        >
        {#if doneOpen}
          {#each done as card (card.id)}<Row
              {card}
              {selected}
              {now}
              {stop}
              quiet
              replies={unread.replies(card.id)}
              look={looks.kindOf(card.id)}
              onlook={(id) => looks.look(id)}
              {onopen}
              {onmenu}
            />{/each}
        {/if}
      {/if}
      <!-- No tasks: nothing under the Coordinator row says so; the empty list does. -->
    </div>
  {/if}
</section>

<style>
  .block {
    display: flex;
    flex: none;
    flex-direction: column;
  }
  .block.boxed:not(:first-child) {
    margin-top: var(--sp-2);
  }
  /* The card takes a faint tint of its project's hue (owner picked A,
     2026-12-11, docs/specs/project-icons.md): the theme's own lightness, so
     every text keeps its contrast; it tells one card from the next, the
     mark says which project it is. */
  .block.boxed {
    padding: 2px;
    background: var(--s2);
    background: oklch(from var(--s2) l 0.02 var(--hue));
    border-radius: var(--r-md);
    box-shadow: inset 0 0 0 1px var(--separator);
    transition:
      background-color var(--dur-3) var(--ease-out),
      box-shadow var(--dur-3) var(--ease-out),
      margin var(--dur-3) var(--ease-out),
      padding var(--dur-3) var(--ease-out);
  }
  /* A quiet project (no work, nothing waits): one line, no frame, its name in
     grey; it keeps its place and its left edge, so only the frame and the
     second line go. */
  .block.boxed.quiet {
    padding-block: 0;
    background: transparent;
    box-shadow: inset 0 0 0 1px transparent;
  }
  /* Quiet lines one under another sit close, like rows. */
  :global(.block.boxed.quiet) + .block.boxed.quiet {
    margin-top: 0;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 2px;
    border-radius: var(--r-sm);
  }
  .head.renaming {
    gap: var(--sp-3);
    min-height: var(--row);
    padding: var(--sp-1) var(--sp-3);
  }
  /* A dragged project would land here. */
  .block.over {
    box-shadow: inset 0 0 0 2px var(--accent);
  }
  /* The head opens the project's Coordinator: a row of its own, two lines. */
  .who {
    display: flex;
    flex: 1;
    align-items: center;
    gap: var(--sp-3);
    min-width: 0;
    /* No inset on the right: the name runs right up to the ring or the chevron. */
    padding: var(--sp-1) 0 var(--sp-1) var(--sp-2);
    color: var(--text);
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  .fold:hover {
    background: var(--s3);
  }
  /* The head is one plaque, the full width of the block: the pointer on the
     Coordinator lights it up to and under More and the chevron. */
  .head:has(.who:hover) {
    background: var(--s3);
  }
  /* The open Coordinator lights the whole head, up to and under the chevron. */
  .head:has(.who[aria-current="page"]) {
    background: var(--sel);
  }
  .head:has(.who[aria-current="page"]) .who {
    background: transparent;
  }
  .badge {
    position: relative;
    display: inline-flex;
    flex: none;
    margin-right: var(--sp-1);
  }
  /* Replies not read yet: the accent dot task rows wear (Row.svelte), on the mark's top right. */
  .new {
    position: absolute;
    top: -3px;
    right: -3px;
    width: 7px;
    height: 7px;
    background: var(--accent);
    border-radius: 50%;
    box-shadow: 0 0 0 2px var(--s2);
  }
  .head:has(.who:hover) .new {
    box-shadow: 0 0 0 2px var(--s3);
  }
  @media (forced-colors: active) {
    .new {
      background: Highlight;
    }
  }
  .two {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }
  .line {
    display: flex;
    align-items: center;
    min-width: 0;
  }
  .name {
    min-width: 0;
    overflow: hidden;
    font: var(--t-small);
    font-weight: 600;
    white-space: nowrap;
    text-overflow: ellipsis;
    transition: color var(--dur-3) var(--ease-out);
  }
  .quiet .name {
    color: var(--text-2);
    font-weight: 500;
  }
  .head:has(.who:hover) .name,
  .head:has(.who[aria-current="page"]) .name {
    color: var(--text);
  }
  .sub {
    max-height: 1rem;
    overflow: hidden;
    color: var(--text-2);
    font: var(--t-caption);
    white-space: nowrap;
    text-overflow: ellipsis;
    transition:
      max-height var(--dur-3) var(--ease-out),
      opacity var(--dur-2) var(--ease-out);
  }
  .quiet .sub {
    max-height: 0;
    opacity: 0;
  }
  /* The mark steps down to the small size and loses its colour: a quiet line draws no eye (owner,
     2026-12-11). Pointer, the open Coordinator or new work bring the colour back. */
  .badge :global(.pmark) {
    transition:
      transform var(--dur-3) var(--ease-out),
      opacity var(--dur-3) var(--ease-out),
      filter var(--dur-3) var(--ease-out);
  }
  .quiet .badge :global(.pmark) {
    opacity: 0.5;
    filter: grayscale(1);
    transform: scale(0.82);
  }
  .quiet .head:has(.who:hover) .badge :global(.pmark),
  .quiet .head:has(.who[aria-current="page"]) .badge :global(.pmark) {
    opacity: 1;
    filter: none;
  }
  /* Finished tasks of a quiet project: a grey word at the line's end that opens them. */
  .later {
    flex: none;
    height: var(--sp-6);
    padding: 0 var(--sp-2);
    color: var(--text-3);
    font: var(--t-caption);
    white-space: nowrap;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  .later:hover {
    color: var(--text);
    background: var(--s3);
  }
  .sub .fresh {
    color: var(--accent);
  }
  .glyph {
    display: inline-flex;
    flex: none;
  }
  /* As narrow as a pointer target may be (24 px), so the chevron stands close to the name; as tall as
     the head, so its fill keeps the block's inset above, beside and below it (owner, 2026-12-10). */
  .fold {
    display: grid;
    flex: none;
    place-items: center;
    align-self: stretch;
    width: 24px;
    min-height: var(--row);
    color: var(--text-2);
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
    transition:
      width var(--dur-3) var(--ease-out),
      min-height var(--dur-3) var(--ease-out),
      opacity var(--dur-2) var(--ease-out),
      visibility var(--dur-3);
  }
  /* The chevron keeps its room but shows only under the pointer or focus (owner, 2026-12-11): a card's
     head is not a link to go to, and the glyph beside it says what a folded block holds. */
  .block:not(.quiet) .fold {
    opacity: 0;
  }
  .head:hover .fold,
  .fold:focus-visible {
    opacity: 1;
  }
  /* A quiet line has nothing to fold: the chevron goes and the name runs to the end. */
  .quiet .fold {
    width: 0;
    height: 0;
    min-height: 0;
    padding: 0;
    overflow: hidden;
    opacity: 0;
    visibility: hidden;
  }
  .chevron {
    display: inline-flex;
    flex: none;
    color: var(--text-2);
    transition: transform var(--dur-2, 0.15s) var(--ease-out, ease);
  }
  /* The "N done" row: a row's size and inset, its chevron where the rows' glyphs stand. */
  .done {
    display: flex;
    flex: none;
    gap: var(--sp-3);
    align-items: center;
    width: 100%;
    min-height: var(--row);
    padding: var(--sp-1) var(--sp-3);
    color: var(--text-2);
    font: var(--t-body);
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  .done:hover {
    background: var(--hover);
  }
  .done .chevron {
    justify-content: center;
    width: 14px;
  }
  /* The rail's count: where the chevron stands, a quiet pill as wide as a glyph. */
  .num {
    display: inline-grid;
    flex: none;
    place-items: center;
    min-width: 14px;
    height: 14px;
    padding: 0 2px;
    color: var(--text-2);
    font: 600 0.625rem / 1 var(--font);
    font-variant-numeric: tabular-nums;
    border-radius: var(--r-pill);
    box-shadow: inset 0 0 0 1px var(--separator);
  }
  .done[aria-expanded="true"] .num {
    color: var(--text);
    background: var(--s3);
  }
  .fold[aria-expanded="false"] .chevron,
  .done[aria-expanded="false"] .chevron {
    transform: rotate(-90deg);
  }
  .end {
    position: relative;
    display: flex;
    flex: none;
    align-self: stretch;
    align-items: center;
    gap: 2px;
  }
  /* More lies over the end of the name, right before the ring or the chevron,
     in the head's own fill, so it takes no width while hidden. */
  .more {
    position: absolute;
    top: 50%;
    right: calc(100% + 2px);
    display: grid;
    place-items: center;
    width: var(--row);
    height: var(--row);
    color: var(--text-2);
    background: var(--s2);
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
    opacity: 0;
    transform: translateY(-50%);
  }
  .head:has(.who:hover) .more {
    background: var(--s3);
  }
  .head:has(.who[aria-current="page"]) .more {
    background: var(--sel);
  }
  .quiet .more {
    background: var(--s1);
  }
  .head:hover .more,
  .more:focus-visible {
    opacity: 1;
  }
  .head .more:hover {
    background: var(--s3);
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
  @media (forced-colors: active) {
    .ghost {
      display: none;
    }
    .block.boxed {
      border: 1px solid CanvasText;
    }
  }
  .name.muted {
    color: var(--text-2);
  }
  .ro {
    display: inline-flex;
    flex: none;
    margin-inline-start: var(--sp-1);
    color: var(--text-3, var(--text-2));
  }
</style>
