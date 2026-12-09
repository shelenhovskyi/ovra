<script lang="ts">
// "Needs you · N" in the top bar (docs/specs/redesign-board.md, N3): the one
// count, and the list of everything that waits. The list is built when it
// opens and kept as it was while it is open (`frozen`); closing it leaves
// the sheet behind as it was.
//
// Dots before the words (owner, 2026-12-06, variant D): each task that waits,
// then each that works, the working ones only while the list is out of
// sight: hidden, or covered by the side (`dots.ts`). While the side lies over the whole
// window the list and the conversation are covered, so the button stays
// there always (owner, 2026-12-06: any task or the Coordinator must be one
// press away) and opens the tasks themselves (`TasksPanel`) instead of the
// list of what waits; with no dots and nothing waiting it reads "Tasks".

import { untrack } from "svelte";
import { taskMark } from "../access/levels";
import { agentSessions } from "../agents/sessions.svelte";
import { approvalQueue } from "../approvals/queue.svelte";
import { runsAway } from "../approvals/runs-in";
import { taskBoards } from "../board/boards.svelte";
import { coordinatorThread, openProposals } from "../coordinator/thread.svelte";
import { cards, factsOf } from "../home/cards";
import { registerBoardCommand } from "../keys/board-commands";
import { announce } from "../kit/announce.svelte";
import { inside } from "../kit/inside";
import Popover from "../kit/Popover.svelte";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { scrollEnd } from "../kit/scroll-end";
import type { PermissionRequest, Project, SessionId } from "../lib/protocol";
import { lookQueue } from "../review/look-queue.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { shown as partsShown } from "../shell/layout.svelte";
import { openProjects } from "../shell/open-projects.svelte";
import { dots } from "./dots";
import { liveNeeds } from "./live.svelte";
import NeedsList from "./NeedsList.svelte";
import { intoProject, projectOfNeed } from "./project";
import { frozen, type Need, waitingTasks } from "./queue";
import TasksPanel from "./TasksPanel.svelte";
import { tasksPanel } from "./tasks-panel.svelte";
import { needsWalk, showNeed } from "./walk.svelte";

let { onclosed }: { /** After the list closed: the board tidies (ADR 0020). */ onclosed?: () => void } = $props();

const { transport, workspace } = useOvra();
const live = liveNeeds(transport);
const looks = lookQueue(transport);
const sessions = agentSessions(transport);

const threads = coordinatorThread(transport);
/** Tasks a Coordinator proposed that wait for Start, in each open project (Checks with you). */
/** Every open project, the window's own among them even before it joined. */
const projects = $derived.by(() => {
  const list = openProjects().list;
  const own = workspace.project;
  return own && !list.some((p) => p.id === own.id) ? [...list, own] : list;
});
$effect(() => {
  for (const project of projects) threads.watch(project.id);
});
/** Tasks a Coordinator proposed that wait for Start, in each open project (Checks with you). */
const proposed = $derived(
  projects.flatMap((project) => openProposals(threads.entries(project.id)).map(({ text }) => ({ project, text }))),
);
const count = $derived(waitingTasks(live.list) + proposed.length);
const approvals = approvalQueue(transport);
const boards = taskBoards(transport);
/** The task list is in sight: its rows turn for the tasks at work, so the button does not. */
const listShown = $derived(partsShown(workspace).list);
const shown = $derived(
  dots(
    projects.flatMap((p) => cards(factsOf(sessions, approvals, boards, p.id, live.list))),
    { working: !listShown },
  ),
);
/** The side lies over the list and the conversation: the button opens the tasks themselves. */
const full = $derived(workspace.side.open && workspace.side.width === "full");
/** The list as it was when it opened; null while closed. */
let opened = $state<Need[] | null>(null);
let now = $state(Date.now());
const openTask = $derived(workspace.place.sheet?.kind === "task" ? workspace.place.sheet.session : null);

// Screen readers hear the count grow, not only see it: once it rests for a
// second, so a start that brings several waits says one count, not a burst
// (A11Y-3). Not when the news itself was just said (a request, a task ready),
// and not when it shrinks: that is the person's own answer, which says its result.
const SETTLE_MS = 1000;
let heard = untrack(() => count);
$effect(() => {
  const now = count;
  if (now === heard) return;
  const wait = setTimeout(() => {
    const grew = now > heard;
    heard = now;
    if (grew) announce(`Needs you: ${now}.`, { unlessSaidWithin: 2 * SETTLE_MS });
  }, SETTLE_MS);
  return () => clearTimeout(wait);
});

// The count rolls to its new number (up when it grows, down when it shrinks)
// and the button warms once when something new needs the person. Not while
// the list loads (a project opened a moment ago): that is no news.
let before = untrack(() => count);
let loading = true;
$effect(() => {
  void workspace.project?.id;
  loading = true;
  const wait = setTimeout(() => (loading = false), SETTLE_MS);
  return () => clearTimeout(wait);
});
let rolled = $state(false);
let rose = $state(false);
let bumps = $state(0);
$effect.pre(() => {
  const next = count;
  untrack(() => {
    if (next === before) return;
    if (loading) {
      before = next;
      return;
    }
    rolled = true;
    rose = next > before;
    if (rose) bumps += 1;
    before = next;
  });
});

$effect(() => {
  if (!opened) return;
  now = Date.now();
  const tick = setInterval(() => (now = Date.now()), 30_000);
  return () => clearInterval(tick);
});

function toggle(): void {
  if (opened || tasksPanel.open) close();
  else if (full) tasksPanel.open = true;
  else opened = [...live.list];
}

function close(): void {
  const was = opened !== null;
  opened = null;
  tasksPanel.open = false;
  if (was) onclosed?.();
}

// The side stepping back uncovers the list: the panel's work is done.
$effect(() => {
  if (!full) tasksPanel.open = false;
});

/** A part by its own name; a task, one agent in its own copy included, by the task's. */
function title(id: SessionId): string {
  const role = sessions.roles.get(id);
  const part = role?.kind === "worker" && role.coordinator !== null ? sessions.partTitle(id) : undefined;
  return part ?? (sessions.byId.get(id)?.title || "Task");
}

function mark(session: SessionId): string | null {
  const info = sessions.byId.get(session);
  return info ? taskMark(info) : null;
}

/** Only a command that leaves its folder: another project's rows carry that project's mark already. */
function away(request: PermissionRequest): string {
  const own = openProjects().list.find((p) => p.id === request.project) ?? workspace.project;
  return runsAway(request, sessions.byId.get(request.session)?.mode, own);
}

/** A row's project, while more than one is open: each row then says which. */
function projectOf(need: Need): Project | null {
  const open = openProjects().list;
  if (open.length < 2) return null;
  const id = projectOfNeed(transport, need);
  return open.find((p) => p.id === id) ?? null;
}

async function openProposed(project: Project): Promise<void> {
  close();
  try {
    await intoProject(transport, workspace, project.id);
  } catch (err) {
    announce(`Could not open the project: ${err instanceof Error ? err.message : String(err)}`);
    return;
  }
  workspace.openCoordinator();
}

/** The row opens its task at the thing that waits, scrolled to it and focused: also when that task is open already. */
function open(need: Need): void {
  close();
  void showNeed(transport, workspace, need);
}

/** Reply opens the question's task with its answer field ready: one press from the menu to typing. */
async function reply(need: Need): Promise<void> {
  close();
  await showNeed(transport, workspace, need);
  const words = () => document.querySelector<HTMLElement>(`[data-need="${CSS.escape(need.key)}"] [data-need-reply]`);
  for (let frame = 0; frame < 30 && !words(); frame++) await new Promise((done) => requestAnimationFrame(done));
  words()?.click();
}

// Mod+J works wherever the board is: the top bar is always there.
const walk = needsWalk(transport);
$effect(() =>
  registerBoardCommand("needs.next", async () => {
    if (opened || tasksPanel.open) close();
    if (!(await walk.go(workspace))) announce("Nothing else needs you.");
  }),
);
$effect(() =>
  registerBoardCommand("needs.next_part", async () => {
    if (opened || tasksPanel.open) close();
    if (!(await walk.goPart(workspace))) announce("Nothing else in this task needs you.");
  }),
);
/** Holds the button and its list: a press on the button toggles, it does not close and reopen. */
let anchor = $state<HTMLDivElement>();
</script>

<!-- Shown when something waits (or its list is open), and always while the side covers the list. -->
<div class="anchor" bind:this={anchor}>
  {#if count > 0 || opened || tasksPanel.open || full}
  <button
    type="button"
    class="btn needs"
    class:waits={count > 0}
    class:dotted={shown.dots.length > 0}
    class:tip={count > 0}
    data-tip={count > 0 ? "Needs you" : undefined}
    data-testid="needs-button"
    aria-expanded={opened !== null || tasksPanel.open}
    aria-haspopup="dialog"
    aria-label={count > 0 || shown.dots.length === 0 ? undefined : "Tasks"}
    onclick={toggle}
    >{#if shown.dots.length > 0}<span class="dots" class:spaced={count > 0} data-testid="needs-dots" aria-hidden="true"
        >{#each shown.dots as dot (dot.id)}<StatusGlyph kind={dot.kind} still={dot.still} />{/each}{#if shown.more > 0}<span
            class="more">+{shown.more}</span
          >{/if}</span
      >{/if}{#if count === 0 && shown.dots.length === 0}Tasks{/if}{#if count > 0 && shown.dots.length === 0}<span class="glyph" aria-hidden="true"><Icon name="person" small /></span>{/if}{#if count > 0}<span class="word">Needs you ·{" "}</span><span class="count"
      >{#key count}<span class="n" class:rolled class:rose>{count}</span>{/key}</span
    >{/if}{#key bumps}{#if bumps > 0}<span class="glow" aria-hidden="true"></span>{/if}{/key}</button
  >
  {/if}
  {#if opened}
    <div class="place" {@attach inside}>
      <Popover label="Needs you" modal={false} around={anchor} onclose={close}>
        <div class="list" data-testid="needs-list" {@attach scrollEnd}>
          <NeedsList rows={frozen(opened, live.list)} {now} {title} {openTask} {mark} {away} project={projectOf} {proposed} onproposed={(p) => void openProposed(p)} onopen={open} onreply={(need) => void reply(need)} look={looks.list} onlook={(lead) => {
              close();
              looks.look(lead);
            }} onlookall={() => {
              close();
              looks.lookAll();
            }} />
        </div>
      </Popover>
    </div>
  {:else if tasksPanel.open}
    <!-- The panel lies above the work, and shows it (owner, 2026-12-06): the window behind dims a little. -->
    <div class="dim" aria-hidden="true"></div>
    <div class="place tasks" {@attach inside}>
      <Popover label="Tasks" onclose={close}>
        <TasksPanel onclose={close} />
      </Popover>
    </div>
  {/if}
</div>

<style>
  .anchor {
    position: relative;
    display: flex;
    min-width: 0;
  }
  .needs {
    position: relative;
  }
  .dots {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-1);
  }
  .dots.spaced {
    margin-inline-end: var(--sp-2);
  }
  /* Only when the top bar folds the words away (TopBar, step 7). */
  .glyph {
    display: none;
  }
  .more {
    font: var(--t-small);
    color: var(--text-2);
  }
  .needs.waits {
    color: var(--waits);
  }
  .count {
    display: inline-block;
    overflow: hidden;
    vertical-align: bottom;
  }
  .n {
    display: inline-block;
  }
  .n.rolled {
    animation: roll-down var(--dur-2) var(--ease-out);
  }
  .n.rolled.rose {
    animation-name: roll-up;
  }
  @keyframes roll-up {
    from {
      opacity: 0;
      transform: translateY(60%);
    }
  }
  @keyframes roll-down {
    from {
      opacity: 0;
      transform: translateY(-60%);
    }
  }
  .glow {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    background: var(--warn);
    opacity: 0;
    pointer-events: none;
    animation: glow calc(var(--dur-3) * 2.5) ease-out;
  }
  @keyframes glow {
    from {
      opacity: 0.22;
    }
  }
  .place {
    position: absolute;
    /* Above the side laid over the whole window (Side's .over). */
    z-index: 30;
    top: calc(100% + var(--sp-1));
    left: 0;
    /* Room for a question's three options and Reply on one line. */
    width: calc(var(--sp-12) * 13);
    max-width: calc(100vw - 2 * var(--sp-4));
  }
  .place.tasks {
    width: auto;
  }
  .place.tasks :global(.popover) {
    box-shadow: var(--shadow);
  }
  .dim {
    position: fixed;
    z-index: 29;
    inset: 0;
    background: color-mix(in srgb, var(--scrim) 45%, transparent);
    pointer-events: none;
    animation: dim-in var(--dur-2) var(--ease-out);
  }
  @keyframes dim-in {
    from {
      opacity: 0;
    }
  }
  .list {
    max-height: 70vh;
    padding-bottom: var(--end-room, 0px);
    overflow: auto;
  }
</style>
