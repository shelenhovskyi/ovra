<script lang="ts">
// The list (docs/specs/redesign-list.md, track L; several projects:
// docs/specs/several-projects.md): the pinned Coordinator row, then the
// project's tasks; with several projects open, one block each
// (ProjectBlock.svelte), each with its own Coordinator row first, and "Open a folder…" and Earlier tasks at the foot. While the
// pointer is over the list or the keyboard is in it, no row moves.
// Keys: Up and Down walk the rows, Home and End jump, Enter opens.
import { agentSessions } from "../agents/sessions.svelte";
import { canStartAgain, startAgainFrom } from "../agents/start-again";
import { isBusy, isEnded } from "../agents/status";
import { repliesWords } from "../agents/unread.svelte";
import { approvalQueue } from "../approvals/queue.svelte";
import { taskBoards } from "../board/boards.svelte";
import { coordinatorBox } from "../coordinator/dock.svelte";
import { coordinatorThread, type RowStatus } from "../coordinator/thread.svelte";
import { type Card, cards, factsOf } from "../home/cards";
import { listCommands } from "../keys/commands";
import { registerContextKeys } from "../keys/context-keys";
import { shownKeys } from "../keys/keybindings";
import { formatShortcut, inBrowserTab, isApple, liveKeys } from "../keys/shortcut";
import { announce } from "../kit/announce.svelte";
import { clock, tickClock } from "../kit/clock.svelte";
import { pressDrag } from "../kit/press-drag";
import UndoLine from "../kit/UndoLine.svelte";
import type { Project, ProjectId, SessionId, TaskKind } from "../lib/protocol";
import { isMenuKey, type MenuAnchor, openContextMenu } from "../menu/context-menu.svelte";
import { liveNeeds } from "../needs/live.svelte";
import { intoProject, intoProjectOf } from "../needs/project";
import { provideSearchExtras } from "../palette/extras";
import type { Entry } from "../palette/sources";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { openAnotherFolder } from "../shell/open-folder";
import { closeBlock, openProjects } from "../shell/open-projects.svelte";
import { type Arranged, arrange, offer, projectGroups } from "../shell/project-groups.svelte";
import { runControl } from "./control";
import GroupBlock from "./GroupBlock.svelte";
import { keepSame, underServed } from "./groups";
import KindPicker from "./KindPicker.svelte";
import { flashIfOpen } from "./open-agent";
import ProjectBlock from "./ProjectBlock.svelte";
import ProjectIconPicker from "./ProjectIconPicker.svelte";
import { numberedRows, rowDigit, rowKeys } from "./row-keys";
import { servedElsewhere } from "./served.svelte";
import { blockKey, keepOrder, latestWork, SORTS, sortBlocks } from "./sort";
import { urgent } from "./urgent";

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
const threads = coordinatorThread(transport);
const waiting = liveNeeds(transport);
const blocks = openProjects();
const served = servedElsewhere(transport);
const groups = projectGroups(transport);
$effect(() => groups.watch());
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
/** Till the last session's blocks and the groups are read, the list shows none, so it never draws blocks that move a moment later. */
const settled = $derived(!blocks.restoring && groups.ready);
/** The blocks as drawn: groups where their first open project stands (docs/specs/project-groups.md). */
const arranged = $derived<Arranged[]>(
  several ? arrange(projects, groups.list) : projects.map((project) => ({ kind: "project", project })),
);
/** Open projects in one folder and in no group: offered once as a group. */
const offered = $derived(several ? offer(projects, groups.list, groups.declined) : null);
/** What is being renamed: a project's or a group's id. */
let renaming = $state<string | null>(null);
/** What is being dragged: a project, or a group as a whole. */
let dragging = $state<{ kind: "project" | "group"; id: string } | null>(null);
/** Where the drag would land now: a project's block, a group, or the strip under the blocks. */
let target = $state<{ kind: "project" | "group" | "end"; id: string } | null>(null);
/** The group just ungrouped, for Undo. */
let ungrouped = $state<{ name: string; projects: ProjectId[] } | null>(null);
/** The cards last drawn, by project and task: a card that did not change keeps its object, and its row stays as it is. */
let drawn = new Map<ProjectId, Map<SessionId, Card>>();
const byProject = $derived.by(() => {
  const fresh = new Map<ProjectId, Card[]>();
  const open = new Set(projects.map((p) => p.id));
  // A task an agent started for a task of a block sits under that task, its own project a block or not.
  for (const id of [...open, ...served.outside(open)])
    fresh.set(id, cards(factsOf(sessions, approvals, boards, id, waiting.list)));
  const names = new Map(projects.map((p) => [p.id, p.name]));
  const gathered = underServed(
    fresh,
    (id) => names.get(id) ?? served.name(id),
    (id) => sessions.roles.get(id)?.task ?? null,
  );
  const next = new Map<ProjectId, Card[]>();
  // A project that is no block keeps none of its other tasks here.
  for (const [id, list] of gathered) if (open.has(id)) next.set(id, keepSame(drawn.get(id) ?? new Map(), list));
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
/** The blocks in the order the person chose (`sort.ts`); a sort by work keeps them put while the list is held. */
let shown: { sort: string; keys: string[] } = { sort: "", keys: [] };
const ordered = $derived.by((): Arranged[] => {
  const sort = blocks.sort;
  const latest = sort === "recent" ? latestWork(sessions.byId.values()) : new Map<ProjectId, number>();
  let out = sortBlocks(arranged, sort, (id) => latest.get(id) ?? 0);
  if (sort === "recent" && held && shown.sort === sort) out = keepOrder(out, shown.keys);
  shown = { sort, keys: out.map(blockKey) };
  return out;
});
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

// Mod+1…9: the Nth row of the block that holds the open page (row-keys.ts).
let nav = $state<HTMLElement>();
$effect(() => {
  const browser = inBrowserTab();
  const off = registerContextKeys([
    { keys: `${rowKeys(browser)}1…9`, title: "Open a row of the open project's tasks", where: "Task list" },
  ]);
  const onkey = (event: KeyboardEvent) => {
    const n = rowDigit(event, apple, browser);
    const project = workspace.project?.id;
    if (n === null || !project || !nav || event.defaultPrevented) return;
    const row = numberedRows(nav, project, several)[n - 1];
    if (!row) return;
    event.preventDefault();
    row.click();
  };
  window.addEventListener("keydown", onkey);
  return () => {
    off();
    window.removeEventListener("keydown", onkey);
  };
});

function run(id: string): void {
  void listCommands()
    .find((c) => c.id === id)
    ?.run();
}

/**
 * Every row answers a right-click (or the menu key): a row with no menu of its own offers what a press
 * on it does. A right-click that opens nothing reads as a broken list, so no row is left without one.
 */
function rowMenu(event: MouseEvent | KeyboardEvent): void {
  if (event.defaultPrevented || !(event.target instanceof Element)) return;
  const row = event.target.closest<HTMLElement>("[data-row]");
  if (!row || !nav?.contains(row)) return;
  const expanded = row.getAttribute("aria-expanded");
  openContextMenu(event, [
    { label: expanded === null ? "Open" : expanded === "true" ? "Fold" : "Unfold", run: () => row.click() },
  ]);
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
    await intoProject(transport, workspace, project, () => workspace.openCoordinator());
  } catch (err) {
    announce(`Could not open the project: ${err instanceof Error ? err.message : String(err)}`);
  }
}

/** Opens a task; one of another block first makes its project the window's, or opens here when that project does not open. */
async function open(id: SessionId): Promise<void> {
  if (flashIfOpen(workspace, id)) return;
  await intoProjectOf(transport, workspace, id, () => workspace.openTask(id));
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

/** The project whose icon and colour the person is choosing, and where under its head they open. */
let dressing = $state<{ project: Project; top: number; left: number } | null>(null);

/** Opens Icon and colour under the block's head, kept within the window. */
function pickIcon(project: Project): void {
  const head = document.querySelector(`[data-project="${CSS.escape(project.id)}"]`)?.getBoundingClientRect();
  const height = 520;
  const below = head ? head.top + 44 : 80;
  const top = below + height > window.innerHeight ? Math.max(8, window.innerHeight - height - 8) : below;
  dressing = { project, top, left: head ? head.left + 8 : 80 };
}

async function setKind(id: SessionId, kind: TaskKind): Promise<void> {
  picking = null;
  try {
    await transport.call({ method: "agents.set_kind", params: { session: id, kind } });
  } catch (err) {
    announce(err instanceof Error ? err.message : String(err));
  }
}

/**
 * A task row's menu. The row decides it, not the session's role: a part that stands as a row of its
 * own (its task's lead is in no list here) is a task to the person and gets everything a task row has.
 */
function menu(at: MenuAnchor, id: SessionId): void {
  const role = sessions.roles.get(id);
  // A part's ask is its lead's, not the person's: Start again belongs to the task.
  const part = role?.kind === "worker" && role.coordinator !== null && role.coordinator !== id;
  const info = sessions.byId.get(id);
  const title = byId.get(id)?.title ?? "task";
  const busy = info ? isBusy(info.status) || info.status.state === "queued" : false;
  const kept = sessions.reviews.get(id);
  openContextMenu(at, [
    { label: "Open", run: () => void open(id) },
    { label: "Change icon…", run: () => pickKind(id) },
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
    info &&
      !busy &&
      !part &&
      canStartAgain(info, kept?.state === "rejected") && {
        label: "Start again",
        run: () => tried(startAgainFrom(transport, workspace, id)),
      },
    sessions.canClose(id) && {
      label: "Archive",
      run: async () => {
        await sessions.close(id);
        if (!sessions.closed.has(id)) return;
        if (workspace.selected === id) workspace.openCoordinator();
        announce(`Archived "${title}". It is in Earlier tasks.`);
      },
    },
  ]);
}

/**
 * An agent's row menu: Open (in the centre only, owner 2026-12-09) and Stop while it works. Never empty:
 * a right-click that opens nothing reads as a broken list.
 */
function agentMenu(at: MenuAnchor, id: SessionId): void {
  const info = sessions.byId.get(id);
  const busy = info ? isBusy(info.status) || info.status.state === "queued" : false;
  openContextMenu(at, [
    { label: "Open", run: () => void open(id) },
    busy && { label: "Stop", run: () => sessions.stop(id) },
  ]);
}

/** A block's More menu: fold or unfold it, rename it, choose its icon and colour, take it out of its group, or close its project. */
function headMenu(at: MenuAnchor, project: Project): void {
  const folded = blocks.isFolded(project.id);
  const group = groups.of(project.id);
  openContextMenu(at, [
    { label: folded ? "Unfold" : "Fold", run: () => blocks.fold(project.id) },
    { label: "Rename", run: () => (renaming = project.id) },
    { label: "Icon and colour…", run: () => pickIcon(project) },
    group && {
      label: "Read only",
      checked: groups.readOnly(project.id),
      run: () => void tried(groups.setReadOnly(project.id, !groups.readOnly(project.id))),
    },
    group && { label: "Take out of the group", run: () => void tried(groups.move(project.id, null)) },
    { label: "Sort projects…", run: () => sortMenu(at) },
    { label: "Close project", run: () => void closeProject(project) },
  ]);
}

/** How the blocks are ordered: dragged by hand, or by one key (`sort.ts`). */
function sortMenu(at: MenuAnchor): void {
  openContextMenu(at, () =>
    SORTS.map(({ sort, label }) => ({ label, checked: blocks.sort === sort, run: () => blocks.setSort(sort) })),
  );
}

/** A group's More menu: fold or unfold it, rename it, or ungroup it (with Undo). */
function groupMenu(at: MenuAnchor, id: string): void {
  const group = groups.list.find((g) => g.id === id);
  if (!group) return;
  const folded = blocks.isFolded(id);
  openContextMenu(at, [
    { label: folded ? "Unfold" : "Fold", run: () => blocks.fold(id) },
    { label: "Rename", run: () => (renaming = id) },
    { label: "Sort projects…", run: () => sortMenu(at) },
    { label: "Ungroup", run: () => void ungroup(id) },
  ]);
}

/** Runs a change to the groups; a refusal is said, nothing else changes. */
async function tried(change: Promise<unknown>): Promise<void> {
  try {
    await change;
  } catch (err) {
    announce(err instanceof Error ? err.message : String(err));
  }
}

async function ungroup(id: string): Promise<void> {
  const group = groups.list.find((g) => g.id === id);
  if (!group) return;
  await tried(groups.ungroup(id));
  ungrouped = { name: group.name, projects: group.projects };
}

async function undoUngroup(): Promise<void> {
  if (!ungrouped) return;
  const { name, projects: ids } = ungrouped;
  ungrouped = null;
  await tried(groups.create(name, ids));
}

/** Groups the offered projects under their folder's name, or adds them to the group their folder already has. */
async function groupOffered(): Promise<void> {
  if (!offered) return;
  const { into, name, projects: offeredProjects } = offered;
  const ids = offeredProjects.map((p) => p.id);
  if (into)
    await tried(
      (async () => {
        for (const id of ids) await groups.move(id, into.id);
      })(),
    );
  else await tried(groups.create(name, ids));
}

/** A new group of the window's project, named at once. */
async function newGroup(): Promise<void> {
  const own = workspace.project;
  if (!own) return;
  try {
    const group = await groups.create("New group", [own.id]);
    renaming = group.id;
  } catch (err) {
    announce(err instanceof Error ? err.message : String(err));
  }
}

async function renameProject(project: Project, name: string | null): Promise<void> {
  renaming = null;
  if (!name) return;
  try {
    const renamed = (await transport.call({ method: "projects.rename", params: { id: project.id, name } })).data;
    blocks.join(renamed);
    if (workspace.project?.id === renamed.id) workspace.project = renamed;
  } catch (err) {
    announce(err instanceof Error ? err.message : String(err));
  }
}

async function renameGroup(id: string, name: string | null): Promise<void> {
  renaming = null;
  if (name) await tried(groups.rename(id, name));
}

/** The ids a dragged block carries: a project's own, or every open project of a group. */
function carried(): ProjectId[] {
  if (!dragging) return [];
  if (dragging.kind === "project") return [dragging.id];
  const id = dragging.id;
  return projects.filter((p) => groups.list.find((g) => g.id === id)?.projects.includes(p.id)).map((p) => p.id);
}

/**
 * A press on a block's head or a group's heading: past a few pixels it drags
 * the block. The pointer carries it (`kit/press-drag.ts`): the app's web view
 * gives HTML drag and drop to its file-drop handler, so a page drop never came.
 */
function dragFrom(event: PointerEvent, what: { kind: "project" | "group"; id: string }): void {
  pressDrag(event, {
    start: () => {
      // Dragging under a sort starts from the order shown, which becomes the person's own.
      if (blocks.sort !== "manual")
        blocks.keep(ordered.flatMap((b) => (b.kind === "group" ? b.projects : [b.project])).map((p) => p.id));
      dragging = what;
    },
    move: (at) => (target = dropTarget(at)),
    drop: (at) => {
      const where = dropTarget(at);
      if (where?.kind === "project") void dropOnProject(where.id);
      else if (where?.kind === "group") void dropOnGroup(where.id);
      else if (where?.kind === "end") void dropAtEnd();
    },
    end: () => {
      dragging = null;
      target = null;
    },
  });
}

/** What the dragged block would land on under the pointer: none outside the list or on itself. */
function dropTarget(at: Element | null): { kind: "project" | "group" | "end"; id: string } | null {
  if (!dragging || !at || !nav?.contains(at)) return null;
  if (at.closest("[data-drop-end]")) return { kind: "end", id: "" };
  const project = at.closest<HTMLElement>("[data-project]")?.dataset.project;
  if (project) return carried().includes(project) ? null : { kind: "project", id: project };
  const group = at.closest<HTMLElement>("[data-group]")?.dataset.group;
  return group && dragging.kind === "project" ? { kind: "group", id: group } : null;
}

/** Dropped on a project's block: into its group before it, or before it at the top. */
async function dropOnProject(target: ProjectId): Promise<void> {
  const what = dragging;
  const ids = carried();
  dragging = null;
  if (!what || ids.includes(target)) return;
  const group = groups.of(target);
  blocks.moveBefore(ids, target);
  if (what.kind === "group") return;
  const own = groups.of(what.id);
  if (group) await tried(groups.move(what.id, group.id, target));
  else if (own) await tried(groups.move(what.id, null));
}

/** Dropped on a group: a project goes in at its end. */
async function dropOnGroup(id: string): Promise<void> {
  const what = dragging;
  dragging = null;
  if (!what || what.kind === "group") return;
  const last = groups.list.find((g) => g.id === id)?.projects.at(-1);
  if (last && last !== what.id)
    blocks.moveBefore([what.id], projects[projects.findIndex((p) => p.id === last) + 1]?.id ?? null);
  await tried(groups.move(what.id, id));
}

/** Dropped under the blocks: out of its group, to the end. */
async function dropAtEnd(): Promise<void> {
  const what = dragging;
  const ids = carried();
  dragging = null;
  if (!what) return;
  blocks.moveBefore(ids, null);
  if (what.kind === "project" && groups.of(what.id)) await tried(groups.move(what.id, null));
}

/** Closes a block's project; for the window's own, the next block opens first, and with none left the start screen shows. */
async function closeProject(project: Project): Promise<void> {
  await closeBlock(transport, workspace, project.id, () => run("palette.close_project"), blocks);
  announce(`Closed ${project.name}.`);
}

// The person's maintenance agent presses Archive, Unarchive or Close project
// over the app's control socket, as the person would here.
$effect(() =>
  transport.onControl?.((message) => {
    void runControl(message, {
      archive: async (id) => {
        await sessions.close(id);
        if (workspace.selected === id && sessions.closed.has(id)) workspace.openCoordinator();
      },
      unarchive: (id) => sessions.reopen(id),
      closeProject: async (id) => {
        const project = blocks.list.find((p) => p.id === id);
        if (project) await closeProject(project);
      },
    }).catch(() => {});
  }),
);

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

{#snippet block(project: Project)}
  <ProjectBlock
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
        onpartmenu={agentMenu}
        onfold={() => blocks.fold(project.id)}
        onheadmenu={(at) => headMenu(at, project)}
        coordinator={{
          open: selected === "coordinator" && !workspace.over && workspace.project?.id === project.id,
          // Every project's Coordinator says what it does ("Working") and marks its unread replies, the
          // window's own as much as another's: a reply waits for the person wherever its project is.
          ...(workspace.project?.id === project.id ? coordinator : threads.status(project.id)),
          title: `${project.name}'s Coordinator: tell it what to do`,
        }}
        oncoordinator={() => void openCoordinatorOf(project.id)}
    renaming={renaming === project.id}
    readOnly={groups.readOnly(project.id)}
    grouped={groups.of(project.id) !== undefined}
    onrename={(name) => void renameProject(project, name)}
    onstartrename={several ? () => (renaming = project.id) : undefined}
    ondrag={several ? (event) => dragFrom(event, { kind: "project", id: project.id }) : undefined}
    over={target?.kind === "project" && target.id === project.id}
  />
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<nav
  bind:this={nav}
  class="list"
  class:rail
  aria-label="Tasks"
  data-toasts-over
  onpointerenter={() => (pointer = true)}
  onpointerleave={() => (pointer = false)}
  onfocusin={(e) => (focus = keyboard(e.target))}
  onfocusout={(e) => (focus = (e.currentTarget as HTMLElement).contains(e.relatedTarget as Node | null))}
  onkeydown={(event) => {
    if (isMenuKey(event)) rowMenu(event);
    else onkeydown(event);
  }}
  oncontextmenu={rowMenu}
>
  {#if !settled}<!-- Nothing yet: see `settled`. -->{:else if !several}<div class="head">
    <button
      type="button"
      class="coordinator"
      data-row="coordinator"
      aria-current={selected === "coordinator" && !workspace.over ? "page" : undefined}
      tabindex={stop === null ? 0 : -1}
      title="The Coordinator: tell it what to do ({shownKeys('agents.new_session', 'Mod+N')} from anywhere) · {hint(`${rowKeys(inBrowserTab())}1`)}{replies ? ` · ${replies}` : ''}"
      onclick={() => workspace.openCoordinator()}
    >
      <span class="badge"><Icon name="network" />{#if replies}<span class="new"></span>{/if}</span>
      <span class="text">
        <span class="title">Coordinator</span>{#if replies}<span class="visually-hidden">, {replies}</span>{/if}
        {#if coordinator.text}<span class="status" class:fresh={coordinator.fresh}>{coordinator.text}</span>{/if}
      </span>
    </button>
  </div>{:else}<div class="head">
    <!-- Home: the Coordinator over all projects (ADR 0038); it hands each ask to the project's own. -->
    <button
      type="button"
      class="home"
      data-row="home"
      aria-current={workspace.over?.key === "home" ? "page" : undefined}
      tabindex="-1"
      title="Home: the Coordinator over all your projects"
      onclick={() => workspace.openOver("home", "Home")}
    >
      <!-- A plain line with a house (owner, 2026-12-11): the Coordinator icon stays the single project's. -->
      <span class="house"><Icon name="home" /></span>
      <span class="text"><span class="title">Home</span></span>
    </button>
  </div>{/if}
  <div class="body">
    {#if !settled}<!-- Nothing yet: see `settled`. -->{:else if offered}
      <div class="offer">
        {#if offered.into}
          <span>{offered.projects.map((p) => p.name).join(", ")} {offered.projects.length > 1 ? "are" : "is"} in the folder {offered.name}. Add to {offered.into.name}?</span>
        {:else}
          <span>{offered.projects.map((p) => p.name).join(", ")} are in one folder, {offered.name}. Group them?</span>
        {/if}
        <span class="acts">
          <button type="button" class="btn sm primary" onclick={() => void groupOffered()}>{offered.into ? "Add" : "Group"}</button>
          <button type="button" class="btn sm" onclick={() => offered && groups.decline(offered.path)}>Not now</button>
        </span>
      </div>
    {/if}
    {#if ungrouped}<div class="offer"><UndoLine text="Ungrouped {ungrouped.name}." onundo={() => void undoUngroup()} /></div>{/if}
    {#each settled ? ordered : [] as item (blockKey(item))}
      {#if item.kind === "group"}
        {@const group = item.group}
        <GroupBlock
          {group}
          count={item.projects.length}
          top={urgent(item.projects.flatMap((p) => byProject.get(p.id) ?? []))}
          folded={blocks.isFolded(group.id) && !item.projects.some((p) => p.id === openIn)}
          renaming={renaming === group.id}
          open={workspace.over?.key === `group:${group.id}`}
          onopen={() => workspace.openOver(`group:${group.id}`, group.name)}
          onfold={() => blocks.fold(group.id)}
          onmenu={(at) => groupMenu(at, group.id)}
          onrename={(name) => void renameGroup(group.id, name)}
          onstartrename={() => (renaming = group.id)}
          over={target?.kind === "group" && target.id === group.id}
          ondrag={(event) => dragFrom(event, { kind: "group", id: group.id })}
          >{#each item.projects as project (project.id)}{@render block(project)}{/each}</GroupBlock
        >
      {:else}
        {@render block(item.project)}
      {/if}
    {/each}
    {#if dragging?.kind === "project" && groups.of(dragging.id)}
      <div class="drop-end" class:over={target?.kind === "end"} data-drop-end>
        Drop here to take it out of the group
      </div>
    {/if}
  </div>
  <div class="foot" data-toasts-above>
    <button type="button" class="row" title={rail ? "Open a folder…" : undefined} onclick={() => void openAnotherFolder()}>
      <Icon name="folder" /><span class="grow">Open a folder…</span>
    </button>
    {#if several}<button type="button" class="row" title={rail ? "New group…" : undefined} onclick={() => void newGroup()}>
        <Icon name="plus" /><span class="grow">New group…</span>
      </button>{/if}
    <button type="button" class="row" title={rail ? "Earlier tasks" : undefined} onclick={() => run("agents.history")}>
      <Icon name="clock" /><span class="grow">Earlier tasks</span>
    </button>
  </div>
</nav>
{#if dressing}
  <ProjectIconPicker {...dressing} onclose={() => (dressing = null)} />
{/if}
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
  /* Home: one line like a quiet project, not a framed card. */
  .home {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    width: 100%;
    min-height: var(--row);
    padding: var(--sp-1) var(--sp-2);
    color: var(--text);
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  .home:hover {
    background: var(--hover);
  }
  .home[aria-current="page"] {
    background: var(--sel);
  }
  .house {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--sp-6);
    height: var(--sp-6);
    color: var(--text-2);
  }
  .home .title {
    font: var(--t-small);
    font-weight: 600;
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







  .offer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-2);
    margin-bottom: var(--sp-2);
    padding: var(--sp-2) var(--sp-3);
    color: var(--text);
    font: var(--t-small);
    background: var(--accent-soft);
    border-radius: var(--r-md);
  }
  .offer .acts {
    display: flex;
    gap: var(--btn-gap);
  }
  .drop-end {
    margin-top: var(--sp-2);
    padding: var(--sp-3);
    color: var(--text-2);
    font: var(--t-caption);
    text-align: center;
    border: 1px dashed var(--separator);
    border-radius: var(--r-md);
  }
  .drop-end.over {
    border-color: var(--accent);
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
    background: var(--hover);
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
  .rail .home,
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
    .coordinator[aria-current="page"]:not(:focus-visible),
    .home[aria-current="page"]:not(:focus-visible) {
      /* Thin and inside, and not while focused: the focus ring is the 2 px ring outside. */
      outline: 1px solid Highlight;
      outline-offset: -1px;
    }
  }
</style>
