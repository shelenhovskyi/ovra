<script lang="ts">
// The list (docs/specs/redesign-list.md, track L; several projects:
// docs/specs/several-projects.md): the pinned Coordinator row, then the
// project's tasks; with several projects open, one block each
// (ProjectBlock.svelte), each with its own Coordinator row first, and "Open a folder…" and Earlier tasks at the foot. While the
// pointer is over the list or the keyboard is in it, no row moves.
// Keys: Up and Down walk the rows, Home and End jump, Enter opens.
import { agentPrefs } from "../agents/prefs.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { isBusy, isEnded } from "../agents/status";
import { repliesWords } from "../agents/unread.svelte";
import { approvalQueue } from "../approvals/queue.svelte";
import { taskBoards } from "../board/boards.svelte";
import { coordinatorBox } from "../coordinator/dock.svelte";
import PlanRing from "../coordinator/memory/PlanRing.svelte";
import type { RowStatus } from "../coordinator/thread.svelte";
import { type Card, cards, factsOf } from "../home/cards";
import { listCommands } from "../keys/commands";
import { formatShortcut, inBrowserTab, isApple, liveKeys } from "../keys/shortcut";
import { announce } from "../kit/announce.svelte";
import { clock, tickClock } from "../kit/clock.svelte";
import type { Project, ProjectId, SessionId, TaskKind } from "../lib/protocol";
import { type MenuAnchor, openContextMenu } from "../menu/context-menu.svelte";
import { liveNeeds } from "../needs/live.svelte";
import { intoProject, intoProjectOf } from "../needs/project";
import { provideSearchExtras } from "../palette/extras";
import type { Entry } from "../palette/sources";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { openAnotherFolder } from "../shell/open-folder";
import { closeBlock, openProjects } from "../shell/open-projects.svelte";
import { keepSame, underServed } from "./groups";
import KindPicker from "./KindPicker.svelte";
import { flashIfOpen, openAgentIn } from "./open-agent";
import ProjectBlock from "./ProjectBlock.svelte";

let {
  coordinator = { text: "", fresh: false, replies: 0 },
  rail = false,
}: {
  /** The Coordinator row's status line and unread replies (`coordinator/thread.svelte.ts`). */
  coordinator?: RowStatus;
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
const blocks = openProjects();
const apple = isApple();
/** The keys as they work here: in a browser tab, Mod+N belongs to the browser and Alt+N stands in. */
const hint = (keys: string) => formatShortcut(liveKeys(keys, inBrowserTab()), apple);

/** The blocks: every open project, the window's own among them even before it joined. */
const projects = $derived.by((): Project[] => {
  const own = workspace.project;
  if (!own) return [];
  return blocks.list.some((p) => p.id === own.id) ? blocks.list : [...blocks.list, own];
});
const several = $derived(projects.length > 1);
/** The cards last drawn, by project and task: a card that did not change keeps its object, and its row stays as it is. */
let drawn = new Map<ProjectId, Map<SessionId, Card>>();
const byProject = $derived.by(() => {
  const fresh = new Map<ProjectId, Card[]>();
  for (const p of projects) fresh.set(p.id, cards(factsOf(sessions, approvals, boards, p.id, waiting.list)));
  // A task an agent started for a task of another block sits under that task.
  const names = new Map(projects.map((p) => [p.id, p.name]));
  const gathered = underServed(
    fresh,
    (id) => names.get(id) ?? "",
    (id) => sessions.roles.get(id)?.task ?? null,
  );
  const next = new Map<ProjectId, Card[]>();
  for (const [id, list] of gathered) next.set(id, keepSame(drawn.get(id) ?? new Map(), list));
  drawn = new Map([...next].map(([id, list]) => [id, new Map(list.map((c) => [c.id, c]))]));
  return next;
});
const all = $derived([...byProject.values()].flat());
const byId = $derived(new Map(all.map((c) => [c.id, c])));
const selected = $derived(workspace.selected);
/** The Coordinator's unread replies in words, for the tooltip and screen readers; none while its page is open. */
const replies = $derived(selected === "coordinator" ? "" : repliesWords(coordinator.replies));
const now = $derived(clock.now);

/** The pointer is over the list, or the keyboard is in it: rows stay put. */
let pointer = $state(false);
let focus = $state(false);
const held = $derived(pointer || focus);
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
/** The row Tab lands on: the open task or part when it is in the list, else none (the Coordinator row). */
const stop = $derived(
  selected !== "coordinator" && all.some((c) => c.id === selected || c.parts.some((p) => p.id === selected))
    ? selected
    : null,
);
/** A folded block shows no rows: the open task's block unfolds while it is open. */
const openIn = $derived(selected === "coordinator" ? null : (sessions.byId.get(selected)?.project ?? null));

$effect(tickClock);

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

/** Opens a block's Coordinator: each project keeps its own (owner, 2026-12-04); another block's first opens its project. */
async function openCoordinatorOf(project: ProjectId): Promise<void> {
  try {
    await intoProject(transport, workspace, project);
  } catch (err) {
    announce(`Could not open the project: ${err instanceof Error ? err.message : String(err)}`);
    return;
  }
  workspace.openCoordinator();
}

/** Opens a task; one of another block first makes its project the window's. */
async function open(id: SessionId): Promise<void> {
  if (flashIfOpen(workspace, id)) return;
  try {
    await intoProjectOf(transport, workspace, id);
  } catch (err) {
    announce(`Could not open its project: ${err instanceof Error ? err.message : String(err)}`);
    return;
  }
  workspace.openTask(id);
}

/** A row's menu: open it, stop it while it works, take back its keep until that is committed, or put it in Earlier tasks. */
/** The task whose icon the person is choosing, and where under its row the icons open. */
let picking = $state<{ id: SessionId; top: number; left: number } | null>(null);

/** Opens the icons under the task's row, kept within the window. */
function pickKind(id: SessionId): void {
  const row = document.querySelector(`[data-row="${CSS.escape(id)}"]`)?.getBoundingClientRect();
  const height = 320;
  const below = row ? row.bottom + 4 : 80;
  const top = below + height > window.innerHeight ? Math.max(8, window.innerHeight - height - 8) : below;
  picking = { id, top, left: row ? row.left + 8 : 80 };
}

async function setKind(id: SessionId, kind: TaskKind): Promise<void> {
  picking = null;
  try {
    await transport.call({ method: "agents.set_kind", params: { session: id, kind } });
  } catch (err) {
    announce(err instanceof Error ? err.message : String(err));
  }
}

function menu(at: MenuAnchor, id: SessionId): void {
  const role = sessions.roles.get(id);
  if (role?.kind === "worker" && role.coordinator) {
    agentMenu(at, id);
    return;
  }
  const info = sessions.byId.get(id);
  const title = byId.get(id)?.title ?? "task";
  const busy = info ? isBusy(info.status) || info.status.state === "queued" : false;
  const kept = sessions.reviews.get(id);
  const hasAgents = (byId.get(id)?.parts.length ?? 0) > 0;
  openContextMenu(at, [
    { label: "Open", run: () => void open(id) },
    { label: "Change icon…", run: () => pickKind(id) },
    // Where its agents open, for every task (owner, 2026-12-08): beside it, or in the centre.
    hasAgents && "separator",
    hasAgents && {
      label: "Open agents beside",
      checked: agentPrefs.agentsOpen === "beside",
      run: () => {
        agentPrefs.agentsOpen = "beside";
      },
    },
    hasAgents && {
      label: "Open agents in the middle",
      checked: agentPrefs.agentsOpen === "middle",
      run: () => {
        agentPrefs.agentsOpen = "middle";
      },
    },
    hasAgents && "separator",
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

/** An agent's row menu (owner, 2026-12-08): open it beside its task or in the centre this once, stop it while it works. */
function agentMenu(at: MenuAnchor, id: SessionId): void {
  const info = sessions.byId.get(id);
  const busy = info ? isBusy(info.status) || info.status.state === "queued" : false;
  openContextMenu(at, [
    { label: "Open beside", run: () => openAgentIn(workspace, sessions, id, "beside") },
    { label: "Open in the middle", run: () => openAgentIn(workspace, sessions, id, "middle") },
    busy && "separator",
    busy && { label: "Stop", run: () => sessions.stop(id) },
  ]);
}

/** A block's More menu: fold or unfold it, or close its project. */
function headMenu(at: MenuAnchor, project: Project): void {
  const folded = blocks.isFolded(project.id);
  openContextMenu(at, [
    { label: folded ? "Unfold" : "Fold", run: () => blocks.fold(project.id) },
    { label: "Close project", run: () => void closeProject(project) },
  ]);
}

/** Closes a block's project; for the window's own, the next block opens first, and with none left the start screen shows. */
async function closeProject(project: Project): Promise<void> {
  await closeBlock(transport, workspace, project.id, () => run("palette.close_project"), blocks);
  announce(`Closed ${project.name}.`);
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
        run: () => void open(card.id),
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
  {#if !several}<div class="head">
    <button
      type="button"
      class="coordinator"
      data-row="coordinator"
      aria-current={selected === "coordinator" ? "page" : undefined}
      tabindex={stop === null ? 0 : -1}
      title="The Coordinator: tell it what to do ({hint('Mod+N')} from anywhere){replies ? ` · ${replies}` : ''}"
      onclick={() => workspace.openCoordinator()}
    >
      <span class="badge"><Icon name="network" />{#if replies}<span class="new"></span>{/if}</span>
      <span class="text">
        <span class="title">Coordinator</span>{#if replies}<span class="visually-hidden">, {replies}</span>{/if}
        {#if coordinator.text}<span class="status" class:fresh={coordinator.fresh}>{coordinator.text}</span>{/if}
      </span>
    </button>
    {#if workspace.project}<PlanRing project={workspace.project.id} onopen={() => workspace.openCoordinator()} />{/if}
  </div>{/if}
  <div class="body">
    {#each projects as project (project.id)}<ProjectBlock
        {project}
        all={byProject.get(project.id) ?? []}
        {sessions}
        {held}
        {now}
        {stop}
        head={several}
        {rail}
        folded={several && blocks.isFolded(project.id) && openIn !== project.id}
        onopen={(id) => void open(id)}
        onmenu={menu}
        onfold={() => blocks.fold(project.id)}
        onheadmenu={(at) => headMenu(at, project)}
        coordinator={{
          open: selected === "coordinator" && workspace.project?.id === project.id,
          ...(workspace.project?.id === project.id ? coordinator : { text: "", fresh: false, replies: 0 }),
          title: `${project.name}'s Coordinator: tell it what to do`,
        }}
        oncoordinator={() => void openCoordinatorOf(project.id)}
      />{/each}
  </div>
  <div class="foot" data-toasts-above>
    <button type="button" class="row" title={rail ? "Open a folder…" : undefined} onclick={() => void openAnotherFolder()}>
      <Icon name="folder" /><span class="grow">Open a folder…</span>
    </button>
    <button type="button" class="row" title={rail ? "Earlier tasks" : undefined} onclick={() => run("agents.history")}>
      <Icon name="clock" /><span class="grow">Earlier tasks</span>
    </button>
  </div>
</nav>
{#if picking}
  {@const { id } = picking}
  <KindPicker
    top={picking.top}
    left={picking.left}
    current={sessions.byId.get(id)?.kind}
    onpick={(kind) => void setKind(id, kind)}
    onclose={() => (picking = null)}
  />
{/if}

<style>
  .list {
    display: flex;
    flex-direction: column;
    min-width: 0;
    height: 100%;
    min-height: 0;
  }
  .head {
    position: relative;
    flex: none;
    padding: var(--sp-2) var(--sp-2) 0;
  }
  /* The plan's ring sits on the row's end, a button of its own. */
  .head > :global(.ring) {
    position: absolute;
    top: calc(var(--sp-2) + 50%);
    right: calc(var(--sp-2) + var(--sp-2));
    transform: translateY(-50%);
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
    position: relative;
    display: grid;
    flex: none;
    place-items: center;
    width: var(--ctl);
    height: var(--ctl);
    color: var(--accent);
    background: var(--accent-soft);
    border-radius: var(--r-pill);
  }
  /* Replies not read yet: the accent dot task rows wear (Row.svelte), on the badge's top right. */
  .new {
    position: absolute;
    top: -1px;
    right: -1px;
    width: 7px;
    height: 7px;
    background: var(--accent);
    border-radius: 50%;
    box-shadow: 0 0 0 2px var(--s2);
  }
  .coordinator:hover .new {
    box-shadow: 0 0 0 2px var(--s3);
  }
  @media (forced-colors: active) {
    .new {
      background: Highlight;
    }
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
    padding: var(--sp-2) var(--sp-2) var(--scroll-end);
    overflow: auto;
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
  /* Folded (rail): the glyphs stay where they were and the words fade out
     (owner, 2026-12-06), so rows keep their place and height and folding only
     narrows the list. The words stay for screen readers and in each row's tooltip. */
  .rail .coordinator,
  .rail .foot .row,
  .rail :global(.row.row.row),
  .rail :global(.head .who),
  .rail :global(.done) {
    overflow: hidden;
    white-space: nowrap;
  }
  .text,
  .grow,
  nav :global(:is(.row .text, .row .name, .row .word, .head .two, .done .count, .group)) {
    transition: opacity var(--dur-2) var(--ease-out);
  }
  .rail .text,
  .rail .grow,
  .rail :global(:is(.row .text, .row .name, .row .word, .head .two, .done .count, .group)) {
    opacity: 0;
  }
  .rail :global(.row .steps) {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .rail :global(.head .end) {
    position: absolute;
    visibility: hidden;
  }
  .rail :global(.empty) {
    display: none;
  }
  /* Forced colours drop the fill and the ring: the open Coordinator row keeps an outline in Highlight. */
  @media (forced-colors: active) {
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
