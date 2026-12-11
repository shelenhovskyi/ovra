<script lang="ts">
// The left panel (owner's design, 2026-12-11; docs/specs/project-rail.md):
// the project rail on the left (Home, groups as frames, the projects where
// something goes on, the quiet ones in "+N") and beside it one panel for what
// the rail has picked: Home's list of what waits everywhere, a group (its
// Coordinator first, then each project's tasks), or one project (its
// Coordinator first, then its tasks, each with its agents as branches). The
// finished tasks of the last day sit in one "Done" block at the foot, with
// "Older" opening Earlier tasks in the centre. While the pointer is over the
// panel or the keyboard is in it, no row moves.
// Keys: Up and Down walk the rows, Home and End jump, Enter opens, Left goes
// to the rail and Right back; Mod+1…9 opens the Nth project of the rail.
import { untrack } from "svelte";
import { SvelteMap } from "svelte/reactivity";
import { agentSessions } from "../agents/sessions.svelte";
import { canStartAgain, startAgainFrom } from "../agents/start-again";
import { isBusy, isEnded } from "../agents/status";
import { repliesWords } from "../agents/unread.svelte";
import { approvalQueue } from "../approvals/queue.svelte";
import { taskBoards } from "../board/boards.svelte";
import { coordinatorBox } from "../coordinator/dock.svelte";
import { coordinatorThread, openProposals, type RowStatus } from "../coordinator/thread.svelte";
import { type Card, cards, factsOf } from "../home/cards";
import { listCommands } from "../keys/commands";
import { registerContextKeys } from "../keys/context-keys";
import { shownKeys } from "../keys/keybindings";
import { inBrowserTab, isApple } from "../keys/shortcut";
import { announce } from "../kit/announce.svelte";
import { clock, tickClock } from "../kit/clock.svelte";
import { pressDrag } from "../kit/press-drag";
import { atWork } from "../kit/status";
import UndoLine from "../kit/UndoLine.svelte";
import type { Group, Project, ProjectId, SessionId, TaskKind } from "../lib/protocol";
import { isMenuKey, type MenuAnchor, openContextMenu } from "../menu/context-menu.svelte";
import { liveNeeds } from "../needs/live.svelte";
import { intoProject, intoProjectOf, projectOfNeed } from "../needs/project";
import { provideSearchExtras } from "../palette/extras";
import type { Entry } from "../palette/sources";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { openAnotherFolder } from "../shell/open-folder";
import { closeBlock, openProjects, showProject } from "../shell/open-projects.svelte";
import { type Arranged, arrange, offer, projectGroups } from "../shell/project-groups.svelte";
import { runControl } from "./control";
import { doneRows } from "./done-rows.svelte";
import { CHIPS, type Chip, matches } from "./filter";
import { DONE_WORDS, keepSame, underServed } from "./groups";
import HomePanel from "./HomePanel.svelte";
import KindPicker from "./KindPicker.svelte";
import NameField from "./NameField.svelte";
import { flashIfOpen } from "./open-agent";
import ProjectBlock from "./ProjectBlock.svelte";
import ProjectIconPicker from "./ProjectIconPicker.svelte";
import { quiet as isQuiet } from "./quiet";
import Row from "./Row.svelte";
import { NO_MARK, type RailMark, railItems, railMark, railOrder, sumMarks } from "./rail/marks";
import Rail from "./rail/Rail.svelte";
import { rowDigit, rowKeys } from "./row-keys";
import { panelScope } from "./scope.svelte";
import { servedElsewhere } from "./served.svelte";

let {
  coordinator = { text: "", fresh: false, replies: 0 },
  narrow = false,
}: {
  /** The window project's Coordinator row: its status line and unread replies (`coordinator/thread.svelte.ts`). */
  coordinator?: RowStatus;
  /**
   * Folded to glyphs (ListShell, owner's design R8): the rail stays, and each
   * row of the panel is its glyph, its name read out and in its tooltip.
   */
  narrow?: boolean;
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

/** Every open project, the window's own among them even before it joined. */
const projects = $derived.by((): Project[] => {
  const own = workspace.project;
  if (!own) return [];
  return blocks.list.some((p) => p.id === own.id) ? blocks.list : [...blocks.list, own];
});
/** Till the last session's projects and the groups are read, the list shows none, so nothing moves a moment later. */
const settled = $derived(!blocks.restoring && groups.ready);
/** Groups where their first open project stands (docs/specs/project-groups.md). */
const arranged = $derived<Arranged[]>(arrange(projects, groups.list));
/** Open projects in one folder and in no group: offered once as a group. */
const offered = $derived(projects.length > 1 ? offer(projects, groups.list, groups.declined) : null);
/** What is being renamed: a project's or a group's id. */
let renaming = $state<string | null>(null);
/** What is being dragged: a project, or a group as a whole. */
let dragging = $state<{ kind: "project" | "group"; id: string } | null>(null);
/** Where the drag would land now: a project, a group, or the strip that takes a project out of its group. */
let target = $state<{ kind: "project" | "group" | "end"; id: string } | null>(null);
/** The group just ungrouped, for Undo. */
let ungrouped = $state<{ name: string; projects: ProjectId[] } | null>(null);
/** The cards last drawn, by project and task: a card that did not change keeps its object, and its row stays as it is. */
let drawn = new Map<ProjectId, Map<SessionId, Card>>();
const byProject = $derived.by(() => {
  const fresh = new Map<ProjectId, Card[]>();
  const open = new Set(projects.map((p) => p.id));
  // A task an agent started for a task of an open project branches from that task, its own project open or not.
  for (const id of [...open, ...served.outside(open)])
    fresh.set(id, cards(factsOf(sessions, approvals, boards, id, waiting.list)));
  const gathered = underServed(
    fresh,
    (id) => projects.find((p) => p.id === id)?.name ?? served.name(id),
    (id) => sessions.roles.get(id)?.task ?? null,
  );
  const next = new Map<ProjectId, Card[]>();
  // A project that is not open keeps none of its other tasks here.
  for (const [id, list] of gathered) if (open.has(id)) next.set(id, keepSame(drawn.get(id) ?? new Map(), list));
  drawn = new Map([...next].map(([id, list]) => [id, new Map(list.map((c) => [c.id, c]))]));
  return next;
});
const all = $derived([...byProject.values()].flat());
const byId = $derived(new Map(all.map((c) => [c.id, c])));
const selected = $derived(workspace.selected);
const now = $derived(clock.now);

// Every open project is read and its Coordinator followed, open in the panel or not: the rail marks them all.
$effect(() => {
  for (const p of projects) {
    sessions.show(p.id).catch(() => {});
    threads.watch(p.id);
  }
});

/** What waits in each open project, from the one Needs you list (ADR 0022). */
const needsByProject = $derived.by(() => {
  const out = new Map<ProjectId, typeof waiting.list>();
  for (const need of waiting.list) {
    const id = projectOfNeed(transport, need);
    if (id) out.set(id, [...(out.get(id) ?? []), need]);
  }
  return out;
});
const marks = $derived(
  new Map(
    projects.map((p) => [p.id, railMark(needsByProject.get(p.id) ?? [], openProposals(threads.entries(p.id)).length)]),
  ),
);
const markOf = (id: ProjectId): RailMark => marks.get(id) ?? NO_MARK;
const groupMarkOf = (group: Group): RailMark => sumMarks(group.projects.map(markOf));

/**
 * A project with nothing going on (`quiet.ts`, one rule over the window's one
 * sources): no task works or waits, its Coordinator neither works, waits nor
 * says anything new, no kept changes wait for a commit. It goes to "+N".
 */
function quietOf(id: ProjectId): boolean {
  const list = byProject.get(id) ?? [];
  const finished = (c: Card) => c.needs === null && DONE_WORDS.has(c.word);
  return isQuiet({
    head: true,
    rows: list.filter((c) => !finished(c)).length,
    foldOpen: false,
    waits: (needsByProject.get(id)?.length ?? 0) + openProposals(threads.entries(id)).length,
    unread: threads.unread(id),
    sessions: sessions.shown(id).map((s) => ({ ...s, setupFailed: sessions.setupFailed(s.id) })),
    answering: threads.answering(id).length > 0,
    draft: Boolean(threads.drafts.get(id)?.trim()),
    keptUncommitted: list
      .filter(finished)
      .some((c) => [c.id, ...c.parts.map((p) => p.id)].some((s) => sessions.reviews.get(s)?.can_undo_keep)),
  });
}
const rail = $derived(railItems(arranged, quietOf, workspace.project?.id ?? null));
const railProjects = $derived(railOrder(rail.shown));
/** Projects the core knows that are not open: the "+N" list finds them too. */
let known = $state<Project[]>([]);
$effect(() => {
  const read = () =>
    transport
      .call({ method: "projects.list" })
      .then((r) => (known = r.data))
      .catch(() => {});
  void read();
  return transport.onEvent((event) => {
    if (event.type === "projects.changed") void read();
  });
});
const others = $derived(known.filter((p) => !projects.some((o) => o.id === p.id)));

/** What the panel shows: the rail's pick; a group whose projects are all closed falls back to the project. */
const scopeGroup = $derived(
  panelScope.group ? (arranged.find((a) => a.kind === "group" && a.group.id === panelScope.group) ?? null) : null,
);
const scope = $derived<"home" | { group: string } | "project">(
  panelScope.value === "home" ? "home" : scopeGroup?.kind === "group" ? { group: scopeGroup.group.id } : "project",
);
// The window's project moved out of the group the panel shows (a toast, Next, a task opened elsewhere): the panel follows it.
$effect(() => {
  const own = workspace.project?.id;
  const group = scopeGroup;
  untrack(() => {
    if (own && group?.kind === "group" && !group.projects.some((p) => p.id === own)) panelScope.set("project");
  });
});
/**
 * The panel's filter (owner's design, R4): Mod+F in the list or the
 * magnifier; words, one state chip, and "All projects" to look in every open
 * project. Esc clears it and the panel is as it was.
 */
let finding = $state(false);
let query = $state("");
let chip = $state<Chip | null>(null);
let everywhere = $state(false);
let findField = $state<HTMLInputElement>();
const cardsOf = (id: ProjectId): Card[] => {
  const list = byProject.get(id) ?? [];
  return finding ? list.filter((c) => matches(c, query, chip)) : list;
};
function startFinding(): void {
  finding = true;
  void Promise.resolve().then(() => findField?.focus());
}
function stopFinding(): void {
  finding = false;
  query = "";
  chip = null;
  everywhere = false;
  root?.querySelector<HTMLElement>('[data-testid="list-find"]')?.focus();
}
/** The projects whose tasks the panel draws. */
const shownProjects = $derived<Project[]>(
  scope === "home"
    ? []
    : finding && everywhere
      ? projects.filter((p) => cardsOf(p.id).length > 0)
      : scopeGroup?.kind === "group"
        ? scopeGroup.projects
        : workspace.project
          ? [projects.find((p) => p.id === workspace.project?.id) ?? workspace.project]
          : [],
);
const panelProject = $derived(scope === "project" ? (shownProjects[0] ?? null) : null);
const panelGroup = $derived(scopeGroup?.kind === "group" && scope !== "home" ? scopeGroup.group : null);
/** The "Done" block's fold, kept per panel: a project's, or a group's. */
const doneKey = $derived(panelGroup?.id ?? panelProject?.id ?? "");
const doneOpen = $derived(doneKey !== "" && doneRows.isOpen(doneKey));
/** Each shown project's finished tasks, as its block hands them over. */
const doneBy = new SvelteMap<ProjectId, Card[]>();
const done = $derived(shownProjects.flatMap((p) => doneBy.get(p.id) ?? []));

/** The Coordinator's unread replies in words, for the tooltip and screen readers; none while its page is open. */
const replies = $derived(selected === "coordinator" ? "" : repliesWords(coordinator.replies));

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
/** The row Tab lands on: the open task or part when it is in the panel, else none (the Coordinator row). */
const stop = $derived(
  selected !== "coordinator" && all.some((c) => c.id === selected || c.parts.some((p) => p.id === selected))
    ? selected
    : null,
);

$effect(tickClock);

let root = $state<HTMLElement>();

// Mod+1…9: the Nth project of the rail (owner's design, R10; row-keys.ts).
$effect(() => {
  const browser = inBrowserTab();
  const apple = isApple();
  const off = registerContextKeys([
    { keys: `${rowKeys(browser)}1…9`, title: "Open a project of the rail", where: "Project rail" },
  ]);
  const onkey = (event: KeyboardEvent) => {
    const n = rowDigit(event, apple, browser);
    if (n === null || event.defaultPrevented) return;
    const project = railProjects[n - 1];
    if (!project) return;
    event.preventDefault();
    void openProject(project.id);
  };
  window.addEventListener("keydown", onkey);
  return () => {
    off();
    window.removeEventListener("keydown", onkey);
  };
});

/** Home: what waits in every project in the panel, Home's Coordinator in the centre (ADR 0038). */
function openHome(): void {
  panelScope.set("home");
  workspace.openOver("home", "Home");
}

/** A project of the rail: the panel shows it, its Coordinator opens (each project keeps its own). */
async function openProject(id: ProjectId): Promise<void> {
  panelScope.set("project");
  await openCoordinatorOf(id);
}

/** A group's word: the panel shows the group, its Coordinator opens in the centre. */
function openGroup(id: string): void {
  const group = groups.list.find((g) => g.id === id);
  if (!group) return;
  panelScope.set({ group: id });
  workspace.openOver(`group:${id}`, group.name);
}

/** A project picked in the "+N" list: opened (and on the rail while it is the window's). */
async function pickProject(project: Project): Promise<void> {
  try {
    if (!blocks.list.some((p) => p.id === project.id)) blocks.join(project);
    panelScope.set("project");
    await showProject(transport, workspace, project.id, () => workspace.openCoordinator());
  } catch (err) {
    announce(`Could not open the project: ${err instanceof Error ? err.message : String(err)}`);
  }
}

/** "+" on the rail: open a folder, or make a group of the window's project. */
function addMenu(at: MenuAnchor): void {
  openContextMenu(at, [
    { label: "Open a folder…", run: () => void openAnotherFolder() },
    projects.length > 0 && { label: "New group…", run: () => void newGroup() },
  ]);
}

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
  if (!row || !root?.contains(row)) return;
  const expanded = row.getAttribute("aria-expanded");
  openContextMenu(event, [
    { label: expanded === null ? "Open" : expanded === "true" ? "Fold" : "Unfold", run: () => row.click() },
  ]);
}

/**
 * Up, Down, Home and End move between the rows; Left on a top-level row goes
 * to the project rail (Left on a task with its agents open folds them first:
 * the row takes that key itself). The foot is reached with Tab.
 */
function onkeydown(event: KeyboardEvent): void {
  if (event.code === "ArrowLeft" && !event.defaultPrevented && document.activeElement?.closest("[data-row]")) {
    event.preventDefault();
    toRail();
    return;
  }
  if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.code)) return;
  const panel = event.currentTarget as HTMLElement;
  const rows = [...panel.querySelectorAll<HTMLElement>("[data-row]")];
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

/** The focus goes to what the rail has picked. */
function toRail(): void {
  const rail = root?.querySelector<HTMLElement>('nav[aria-label="Projects"]');
  (
    rail?.querySelector<HTMLElement>('[data-rail][aria-current="true"]') ??
    rail?.querySelector<HTMLElement>("[data-rail]")
  )?.focus();
}

/** Back from the rail: the open row of the panel, else its first. */
function toPanel(): void {
  const panel = root?.querySelector<HTMLElement>(".panel");
  (
    panel?.querySelector<HTMLElement>('[data-row][aria-current="page"]') ??
    panel?.querySelector<HTMLElement>("[data-row]")
  )?.focus();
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

/** A project's menu (its avatar, its heading): rename it, choose its icon and colour, take it out of its group, or close its project. */
function headMenu(at: MenuAnchor, project: Project): void {
  const group = groups.of(project.id);
  openContextMenu(at, [
    { label: "Rename", run: () => (renaming = project.id) },
    { label: "Icon and colour…", run: () => pickIcon(project) },
    group && {
      label: "Read only",
      checked: groups.readOnly(project.id),
      run: () => void tried(groups.setReadOnly(project.id, !groups.readOnly(project.id))),
    },
    group && { label: "Take out of the group", run: () => void tried(groups.move(project.id, null)) },
    { label: "Close project", run: () => void closeProject(project) },
  ]);
}

/** A group's menu: rename it, or ungroup it (with Undo). */
function groupMenu(at: MenuAnchor, id: string): void {
  const group = groups.list.find((g) => g.id === id);
  if (!group) return;
  openContextMenu(at, [
    {
      label: "Rename",
      run: () => {
        renaming = id;
      },
    },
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
    start: () => (dragging = what),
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
  if (!dragging || !at || !root?.contains(at)) return null;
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

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="list"
  class:narrow
  bind:this={root}
  data-toasts-over
  onpointerenter={() => (pointer = true)}
  onpointerleave={() => (pointer = false)}
  onkeydown={(event) => {
    // Mod+F while the focus is in the list filters its tasks (the conversation keeps Mod+F for its own find).
    const mod = isApple() ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
    if (event.code === "KeyF" && mod && !event.shiftKey && !event.altKey && scope !== "home") {
      event.preventDefault();
      event.stopPropagation();
      startFinding();
    }
  }}
>
  {#if settled}
    <Rail
      items={rail.shown}
      tucked={rail.tucked}
      {others}
      {scope}
      current={workspace.project?.id ?? null}
      mark={markOf}
      groupMark={groupMarkOf}
      onhome={openHome}
      onproject={(id) => void openProject(id)}
      ongroup={openGroup}
      onprojectmenu={headMenu}
      ongroupmenu={groupMenu}
      onadd={addMenu}
      onpick={(project) => void pickProject(project)}
      ondrag={dragFrom}
      over={target}
      dragging={dragging?.kind === "project" && groups.of(dragging.id) !== undefined}
      onleave={toPanel}
    />
  {/if}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <nav
    class="panel"
    aria-label="Tasks"
    onfocusin={(e) => (focus = keyboard(e.target))}
    onfocusout={(e) => (focus = (e.currentTarget as HTMLElement).contains(e.relatedTarget as Node | null))}
    onkeydown={(event) => {
      if (isMenuKey(event)) rowMenu(event);
      else onkeydown(event);
    }}
    oncontextmenu={rowMenu}
  >
    {#if !settled}<!-- Nothing yet: see `settled`. -->{:else if scope === "home"}
      <!-- A row opens its task in its project, and the panel follows it there. -->
      <HomePanel
        {projects}
        onopen={(id) => {
          panelScope.set("project");
          void open(id);
        }}
        oncoordinator={(id) => {
          panelScope.set("project");
          void openCoordinatorOf(id);
        }}
      />
    {:else}
      {#if finding}
        <div class="finder">
          <div class="field">
            <Icon name="search" small />
            <input
              bind:this={findField}
              bind:value={query}
              type="search"
              placeholder="Filter tasks"
              aria-label="Filter tasks"
              onkeydown={(event) => {
                if (event.code === "Escape") {
                  event.preventDefault();
                  event.stopPropagation();
                  stopFinding();
                }
              }}
            />
            <button type="button" class="icon-btn sm" aria-label="Clear the filter" title="Clear (Esc)" onclick={stopFinding}
              ><Icon name="close" small /></button
            >
          </div>
          <div class="chips" role="group" aria-label="Show only">
            {#each CHIPS as c (c.chip)}
              <button
                type="button"
                class="chip"
                aria-pressed={chip === c.chip}
                onclick={() => (chip = chip === c.chip ? null : c.chip)}>{c.label}</button
              >
            {/each}
            <button type="button" class="chip" aria-pressed={everywhere} onclick={() => (everywhere = !everywhere)}
              >All projects</button
            >
          </div>
        </div>
      {:else}
      <div class="top">
        <div class="names">
          {#if panelGroup}
            <span class="crumb">Group · {shownProjects.length} {shownProjects.length === 1 ? "project" : "projects"}</span>
          {:else if panelProject && groups.of(panelProject.id)}
            {@const group = groups.of(panelProject.id)}
            {#if group}<button type="button" class="crumb link" title="Open the group {group.name}" onclick={() => openGroup(group.id)}
                >{group.name} ›</button
              >{/if}
          {/if}
          {#if renaming !== null && renaming === (panelGroup?.id ?? panelProject?.id)}
            <NameField
              value={panelGroup?.name ?? panelProject?.name ?? ""}
              label="Name of {panelGroup?.name ?? panelProject?.name}"
              onsave={(name) =>
                panelGroup ? void renameGroup(panelGroup.id, name) : panelProject && void renameProject(panelProject, name)}
            />
          {:else}
            <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
            <h2
              class="name"
              class:muted={panelProject !== null && groups.readOnly(panelProject.id)}
              title={panelGroup?.name ?? panelProject?.name}
              ondblclick={() => (renaming = panelGroup?.id ?? panelProject?.id ?? null)}
            >
              {panelGroup?.name ?? panelProject?.name ?? ""}
            </h2>
          {/if}
        </div>
        <button
          type="button"
          class="icon-btn"
          data-testid="list-find"
          aria-label="Filter tasks"
          title="Filter tasks ({isApple() ? '⌘F' : 'Ctrl+F'})"
          onclick={startFinding}><Icon name="search" small /></button
        >
        <button
          type="button"
          class="icon-btn"
          aria-label="More for {panelGroup?.name ?? panelProject?.name}"
          title="More"
          onclick={(event) =>
            panelGroup ? groupMenu(event, panelGroup.id) : panelProject && headMenu(event, panelProject)}
          ><Icon name="more" small /></button
        >
      </div>
      {/if}
      {#if offered && !finding}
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
      <div class="body">
        <!-- The Coordinator is the first row, pinned (owner's design, R1, R2): the project's own, or the group's. -->
        {#if finding}<!-- Filtering: tasks only. -->{:else if panelGroup}
          {@const g = panelGroup}
          <button
            type="button"
            class="coordinator"
            data-row="group:{g.id}"
            aria-current={workspace.over?.key === `group:${g.id}` ? "page" : undefined}
            tabindex={stop === null ? 0 : -1}
            title="The {g.name} Coordinator: tell it what to do across the group"
            onclick={() => openGroup(g.id)}
          >
            <span class="badge"><Icon name="conversation" small /></span>
            <span class="text"><span class="title">Coordinator</span></span>
          </button>
        {:else if panelProject}
          <button
            type="button"
            class="coordinator"
            data-row="coordinator"
            aria-current={selected === "coordinator" && !workspace.over ? "page" : undefined}
            tabindex={stop === null ? 0 : -1}
            title="The Coordinator: tell it what to do ({shownKeys('agents.new_session', 'Mod+N')} from anywhere){replies ? ` · ${replies}` : ''}"
            onclick={() => workspace.openCoordinator()}
          >
            <span class="badge"><Icon name="conversation" small />{#if replies}<span class="new"></span>{/if}</span>
            <span class="text"
              ><span class="title">Coordinator</span>{#if replies}<span class="visually-hidden">, {replies}</span>{/if}</span
            >
            {#if coordinator.text}<span class="status" class:fresh={coordinator.fresh}>{coordinator.text}</span>{/if}
          </button>
        {/if}
        {#each shownProjects as project (project.id)}
          <ProjectBlock
            {project}
            all={cardsOf(project.id)}
            find={finding ? query : ""}
            {sessions}
            {held}
            {now}
            {stop}
            head={panelGroup !== null || (finding && everywhere)}
            rail={narrow}
            {doneOpen}
            bind:done={() => doneBy.get(project.id) ?? [], (list) => doneBy.set(project.id, list)}
            onopen={(id) => void open(id)}
            onmenu={menu}
            onpartmenu={agentMenu}
            onheadmenu={(at) => headMenu(at, project)}
            onproject={() => void openProject(project.id)}
            renaming={renaming === project.id}
            readOnly={groups.readOnly(project.id)}
            onrename={(name) => void renameProject(project, name)}
            onstartrename={() => (renaming = project.id)}
            ondrag={(event) => dragFrom(event, { kind: "project", id: project.id })}
            over={target?.kind === "project" && target.id === project.id}
          />
        {/each}
        {#if finding && shownProjects.every((p) => cardsOf(p.id).length === 0)}<p class="none">No task matches</p>{/if}
      </div>
      <!-- One "Done" block (owner's design, R1): the last day's finished tasks; Older opens Earlier tasks in the centre. -->
      <div class="foot" data-toasts-above>
        {#if done.length > 0}
          <button
            type="button"
            class="done"
            data-row="done:{doneKey}"
            tabindex="-1"
            aria-expanded={doneOpen}
            title={narrow ? `${doneOpen ? "Hide" : "Show"} ${done.length} done` : undefined}
            onclick={() => doneRows.toggle(doneKey)}
            >{#if narrow}<span class="num" aria-hidden="true">{done.length}</span>{/if}<span class="count"
              >Done · {done.length}</span
            >{#if !narrow}<span class="chevron" aria-hidden="true"><Icon name="chevron" small /></span>{/if}</button
          >
          {#if doneOpen}
            {#each done as card (card.id)}<Row
                {card}
                {selected}
                {now}
                {stop}
                quiet
                replies={0}
                look={null}
                onlook={() => {}}
                onopen={(id) => void open(id)}
                onmenu={menu}
              />{/each}
          {/if}
        {/if}
        {#if doneOpen || done.length === 0}
          <button
            type="button"
            class="older"
            data-row="older"
            tabindex="-1"
            title="Earlier tasks"
            onclick={() => run("agents.history")}
            ><Icon name="clock" small /><span class="grow">Older</span><Icon name="external" small /></button
          >
        {/if}
      </div>
    {/if}
  </nav>
</div>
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
    min-width: 0;
    height: 100%;
    min-height: 0;
  }
  .panel {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .top {
    display: flex;
    flex: none;
    align-items: flex-end;
    gap: var(--sp-2);
    margin: 0 var(--sp-2);
    padding: var(--sp-3) var(--sp-1) var(--sp-2) var(--sp-3);
    border-bottom: 1px solid var(--separator);
  }
  .names {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .crumb {
    align-self: flex-start;
    color: var(--text-2);
    font: var(--t-caption);
  }
  .crumb.link {
    padding: 0;
    background: transparent;
    border: 0;
    cursor: pointer;
  }
  .crumb.link:hover {
    color: var(--text);
  }
  .name {
    margin: 0;
    overflow: hidden;
    font: var(--t-title, 600 19px / 1.25 var(--font));
    font-size: 19px;
    font-weight: 600;
    letter-spacing: -0.01em;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .name.muted {
    color: var(--text-2);
  }
  .icon-btn {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--ctl);
    height: var(--ctl);
    color: var(--text-2);
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  .icon-btn:hover {
    color: var(--text);
    background: var(--hover);
  }
  .finder {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: var(--sp-2);
    margin: 0 var(--sp-2);
    padding: var(--sp-2) 0;
    border-bottom: 1px solid var(--separator);
  }
  .field {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    height: var(--ctl);
    padding: 0 var(--sp-1) 0 var(--sp-3);
    color: var(--text-2);
    background: var(--s3);
    border-radius: var(--r-sm);
  }
  .field:focus-within {
    box-shadow: 0 0 0 1px var(--accent);
  }
  .field input {
    flex: 1;
    min-width: 0;
    color: var(--text);
    font: inherit;
    background: transparent;
    border: 0;
    outline: none;
  }
  .field input::-webkit-search-cancel-button {
    display: none;
  }
  .icon-btn.sm {
    width: 24px;
    height: 24px;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-1);
  }
  .chip {
    height: 24px;
    padding: 0 var(--sp-2);
    color: var(--text-2);
    font: var(--t-caption);
    background: transparent;
    border: 1px solid var(--separator);
    border-radius: var(--r-pill);
    cursor: pointer;
  }
  .chip:hover {
    color: var(--text);
    background: var(--hover);
  }
  .chip[aria-pressed="true"] {
    color: var(--text);
    background: var(--sel);
    border-color: var(--text-3);
  }
  .none {
    margin: var(--sp-3);
    color: var(--text-2);
  }
  .coordinator {
    position: relative;
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--sp-3);
    width: 100%;
    min-height: var(--row);
    padding: var(--sp-1) var(--sp-3);
    color: var(--text);
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  .coordinator:hover {
    background: var(--hover);
  }
  .coordinator[aria-current="page"] {
    background: var(--sel);
  }
  .badge {
    position: relative;
    display: grid;
    flex: none;
    place-items: center;
    width: 16px;
    color: var(--text-2);
  }
  /* Replies not read yet: the accent dot task rows wear (Row.svelte), on the icon's top right. */
  .new {
    position: absolute;
    top: -3px;
    right: -4px;
    width: 7px;
    height: 7px;
    background: var(--accent);
    border-radius: 50%;
    box-shadow: 0 0 0 2px var(--s1);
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
    font-weight: 500;
  }
  .status {
    flex: none;
    max-width: 45%;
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
    margin: var(--sp-2) var(--sp-2) 0;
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
  .foot {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: 2px;
    max-height: 45%;
    margin: 0 var(--sp-2);
    padding: var(--sp-2) 0;
    overflow: auto;
    border-top: 1px solid var(--separator);
  }
  .done,
  .older {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    min-height: var(--row);
    padding: 0 var(--sp-3);
    color: var(--text-2);
    font: var(--t-small);
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  .done {
    font-weight: 500;
  }
  .done:hover,
  .older:hover {
    color: var(--text);
    background: var(--hover);
  }
  .count,
  .grow {
    flex: 1;
  }
  .done .chevron {
    display: inline-flex;
    transform: rotate(-90deg);
    transition: transform var(--dur-2) var(--ease-out);
  }
  .done[aria-expanded="true"] .chevron {
    transform: none;
  }
  .num {
    display: grid;
    flex: none;
    place-items: center;
    min-width: 14px;
    color: var(--text-2);
    font: var(--t-caption);
  }
  /* Folded to glyphs (owner's design, R8): the rail stays, the panel keeps each row's glyph and its
     place; the words fade out and stay for screen readers and in each row's tooltip. */
  .narrow .top,
  .narrow .finder {
    display: none;
  }
  .narrow .coordinator,
  .narrow .done,
  .narrow .older,
  .narrow :global(.row.row.row),
  .narrow :global(.head .who) {
    overflow: hidden;
    white-space: nowrap;
  }
  .text,
  .grow,
  .count,
  .panel :global(:is(.row .text, .row .name, .row .word, .head .name)) {
    transition: opacity var(--dur-2) var(--ease-out);
  }
  .narrow .text,
  .narrow .grow,
  .narrow .count,
  .narrow .status,
  .narrow .older :global(svg:last-child),
  .narrow :global(:is(.row .text, .row .name, .row .word, .head .name)) {
    opacity: 0;
  }
  .narrow .offer {
    display: none;
  }
  @media (forced-colors: active) {
    .coordinator[aria-current="page"]:not(:focus-visible) {
      outline: 1px solid Highlight;
      outline-offset: -1px;
    }
  }
</style>
