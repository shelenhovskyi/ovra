<script lang="ts">
// "Needs you · N" in the top bar (docs/specs/redesign-board.md, N3): the one
// count, and the list of everything that waits. The list is built when it
// opens and kept as it was while it is open (`frozen`); closing it leaves
// the sheet behind as it was.
import { untrack } from "svelte";
import { taskMark } from "../access/levels";
import { agentSessions } from "../agents/sessions.svelte";
import { runsAway } from "../approvals/runs-in";
import { coordinatorThread, openProposals } from "../coordinator/thread.svelte";
import { registerBoardCommand } from "../keys/board-commands";
import { announce } from "../kit/announce.svelte";
import { inside } from "../kit/inside";
import Popover from "../kit/Popover.svelte";
import type { PermissionRequest, Project, SessionId } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { openProjects } from "../shell/open-projects.svelte";
import { liveNeeds } from "./live.svelte";
import NeedsList from "./NeedsList.svelte";
import { intoProject, projectOfNeed } from "./project";
import { frozen, type Need, waitingTasks } from "./queue";
import { needsWalk, openNeed } from "./walk.svelte";

let { onclosed }: { /** After the list closed: the board tidies (ADR 0020). */ onclosed?: () => void } = $props();

const { transport, workspace } = useOvra();
const live = liveNeeds(transport);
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
  if (opened) close();
  else opened = [...live.list];
}

function close(): void {
  opened = null;
  onclosed?.();
}

function title(lead: SessionId): string {
  return sessions.partTitle(lead) ?? (sessions.byId.get(lead)?.title || "Task");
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

function open(need: Need): void {
  close();
  void openNeed(transport, workspace, need);
}

// Mod+J works wherever the board is: the top bar is always there.
const walk = needsWalk(transport);
$effect(() =>
  registerBoardCommand("needs.next", async () => {
    if (opened) close();
    if (!(await walk.go(workspace))) announce("Nothing else needs you.");
  }),
);
$effect(() =>
  registerBoardCommand("needs.next_part", async () => {
    if (opened) close();
    if (!(await walk.goPart(workspace))) announce("Nothing else in this task needs you.");
  }),
);
</script>

<!-- Shown only when something waits (or its list is open): a zero says nothing to act on. -->
<div class="anchor">
  {#if count > 0 || opened}
  <button
    type="button"
    class="btn needs"
    class:waits={count > 0}
    data-testid="needs-button"
    aria-expanded={opened !== null}
    aria-haspopup="dialog"
    onclick={toggle}
    >Needs you · <span class="count"
      >{#key count}<span class="n" class:rolled class:rose>{count}</span>{/key}</span
    >{#key bumps}{#if bumps > 0}<span class="glow" aria-hidden="true"></span>{/if}{/key}</button
  >
  {/if}
  {#if opened}
    <div class="place" {@attach inside}>
      <Popover label="Needs you" onclose={close}>
        <div class="list" data-testid="needs-list">
          <NeedsList rows={frozen(opened, live.list)} {now} {title} {openTask} {mark} {away} project={projectOf} {proposed} onproposed={(p) => void openProposed(p)} onopen={open} />
        </div>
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
    z-index: 10;
    top: calc(100% + var(--sp-1));
    left: 0;
    width: calc(var(--sp-12) * 11);
    max-width: calc(100vw - 2 * var(--sp-4));
  }
  .list {
    max-height: 70vh;
    overflow: auto;
  }
</style>
