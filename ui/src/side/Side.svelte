<script lang="ts">
// The side beside the centre (docs/specs/redesign-list.md, SD): closed until
// the person opens it ("Changes N" in the task header, "Show changes" in the
// review dock, `side.toggle`, Files on the Coordinator page), then one for the
// whole window: moving between tasks and the Coordinator keeps it as it was. Tabs Changes, Files,
// Terminal, Preview and Activity, each for the task's copy or for the
// person's project; the Coordinator page's side shows the project only.
//
// Two widths. Side sits in its slot beside the conversation, as wide as the
// person dragged the handle between them (ListShell). Full lies over the
// whole window (Mod+Shift+Enter, or hiding the list and the conversation with
// the top bar's part switches; owner 2026-12-08: no expand button) and nothing under
// it moves: the slot keeps its header, the body moves into the overlay, which
// covers the element marked `data-side-full` (list and centre), else the
// window. `Esc` steps back (the shell calls `escapeInnermost`); so do the
// overlay's back and collapse buttons.
//
// The parts are the existing ones: the review tab, the task's Code tab, the
// project's Code sheet, the Git panel, terminals, Preview, servers, the
// activity log. `dock` is what the overlay shows under a task's changes (the
// review's decision bar), so the person can decide without stepping back.

import { type Snippet, tick, untrack } from "svelte";
import { MediaQuery, SvelteMap } from "svelte/reactivity";
import DidAlone from "../access/DidAlone.svelte";
import { agentPrefs } from "../agents/prefs.svelte";
import { providers } from "../agents/providers.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { isBusy, isEnded } from "../agents/status";
import AuditLog from "../audit/AuditLog.svelte";
import { codeHost, codeSlot } from "../code/host.svelte";
import TaskCode from "../code/TaskCode.svelte";
import { reviewInbox } from "../inbox/reviews.svelte";
import { registerBoardCommand } from "../keys/board-commands";
import { registerCommand } from "../keys/commands";
import { focusWhenDrawn } from "../kit/drawn";
import { appear, type Box, reveal } from "../kit/motion";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { inBackground, WORD, WORD_GLYPH, type Word, waitingFor, word, wordStatus } from "../kit/status";
import type { GitOperation, SessionId, SessionInfo } from "../lib/protocol";
import type { SimulatorStatus } from "../lib/protocol/simulator";
import { isMenuKey, type MenuAnchor, openContextMenu } from "../menu/context-menu.svelte";
import { handleOpenInPreview } from "../menu/file-items";
import { liveNeeds } from "../needs/live.svelte";
import { needsOf } from "../needs/queue";
import { openReview } from "../review/open-review.svelte";
import ReviewTab from "../review/ReviewTab.svelte";
import { runningNow } from "../running/running.svelte";
import ServersPanel from "../servers/ServersPanel.svelte";
import { ProjectServers } from "../servers/servers.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import type { Side, SideTab } from "../shell/workspace.svelte";
import { showsTab } from "../simulator/model";
import SimulatorPanel from "../simulator/SimulatorPanel.svelte";
import Preview from "../task/Preview.svelte";
import ProjectPreview from "../task/ProjectPreview.svelte";
import { taskPages } from "../task/pages";
import { openInPreview, shownPage, shownProjectPage, shownServer } from "../task/preview-wish.svelte";
import { ownServers } from "../task/tabs";
import AgentTerminalPane from "../terminal/AgentTerminalPane.svelte";
import { agentTerminals } from "../terminal/agent-terminals.svelte";
import { openTerminalIn } from "../terminal/open-in";
import { terminalProjects } from "../terminal/sessions.svelte";
import AgentCommands from "./AgentCommands.svelte";
import AgentFiles from "./AgentFiles.svelte";
import AgentGit from "./AgentGit.svelte";
import AgentSwitch from "./AgentSwitch.svelte";
import { folderAgent, ownFolders } from "./agent-folder";
import { changesSide, keepChangesWidth } from "./changes-width";
import Data from "./Data.svelte";
import { hiddenTabs } from "./hidden-tabs.svelte";
import Logs from "./Logs.svelte";
import Monitor from "./Monitor.svelte";
import { changesKey, commandRuns, railMarks, type TabMark, tabMarkText } from "./marks";
import {
  changeCount,
  changedSessions,
  loadSide,
  type RailId,
  type RailItem,
  railItems,
  railShown,
  saveSide,
  shownTabs,
  showsTerminal,
  tabChoices,
} from "./model";
import { folderToProject, sidePick } from "./pick.svelte";

let { dock }: { dock?: Snippet } = $props();

const { transport, workspace } = useOvra();
const sessions = agentSessions(transport);
const inbox = reviewInbox(transport);
const names = providers(transport);
const servers = new ProjectServers(transport);
const needs = liveNeeds(transport);

// The side kept from an earlier sitting, unless this sitting changed it already.
const kept = loadSide();
if (kept && !workspace.side.open) workspace.side = kept;
$effect(() => saveSide($state.snapshot(workspace.side)));

$effect(() => registerBoardCommand("side.toggle", () => workspace.toggleSide()));
$effect(() => registerBoardCommand("side.expand", () => widen()));
$effect(() =>
  registerBoardCommand("side.tabs", () => {
    if (!side.open) set({ open: true });
    void tick().then(() => {
      const box = rail?.getBoundingClientRect();
      if (box) chooseTabs({ x: box.left, y: box.top, returnFocus: (current && tabButtons[current.id]) ?? null });
    });
  }),
);

/** The rail's own menu (right-click, Shift+F10 or "Choose side tabs"): which buttons it shows. */
function chooseTabs(at: MenuAnchor): void {
  openContextMenu(at, () =>
    tabChoices(available, hiddenTabs.ids).map((choice) => ({
      label: choice.label,
      checked: choice.shown,
      disabled: choice.locked,
      run: () => hiddenTabs.toggle(choice.id),
    })),
  );
}

const side = $derived(workspace.side);
const selected = $derived(workspace.selected);
const info = $derived(selected === "coordinator" ? null : (sessions.byId.get(selected) ?? null));
const project = $derived(info?.project ?? workspace.project?.id ?? null);
/** The simulators on this computer, asked for each project: the rail shows its button (docs/specs/simulator.md). */
let simulator = $state<SimulatorStatus | null>(null);
/** Cleared when the side goes: an answer that comes after reads nothing of it. */
let mounted = true;
$effect(() => () => {
  mounted = false;
});
async function findSimulators(of: string | null): Promise<void> {
  let found: SimulatorStatus | null = null;
  try {
    found = (await transport.call({ method: "simulator.status", params: of ? { project: of } : {} })).data;
  } catch {
    // None found: the tab stays away.
  }
  if (mounted && of === project) simulator = found;
}
$effect(() => {
  const of = project;
  untrack(() => void findSimulators(of));
});
// On its tab, what runs is asked again now and then: an agent may have started one.
const SIMULATORS_EVERY_MS = 3000;
$effect(() => {
  const of = project;
  if (!side.open || tab !== "simulator") return;
  untrack(() => void findSimulators(of));
  const timer = setInterval(() => void findSimulators(of), SIMULATORS_EVERY_MS);
  return () => clearInterval(timer);
});
/** Whether the task (or the project) has a log source: its Logs tab shows only then (docs/specs/logs.md). */
let logs = $state(false);
async function findLogs(of: string | null, task: SessionId | null): Promise<void> {
  if (!of) return;
  let found = false;
  try {
    const params = task ? { project: of, session: task, limit: 1 } : { project: of, limit: 1 };
    found = (await transport.call({ method: "logs.read", params })).data.sources.length > 0;
  } catch {
    // An older core: no tab.
  }
  if (mounted && of === project && task === (info?.id ?? null)) logs = found;
}
$effect(() => {
  const [of, task] = [project, info?.id ?? null];
  untrack(() => void findLogs(of, task));
});
// A server that starts, or a run an agent leaves, may be the first source.
$effect(() =>
  transport.onEvent((event) => {
    if (logs) return;
    if (event.type === "servers.status" || event.type === "agents.background") {
      void findLogs(project, info?.id ?? null);
    }
  }),
);
/** Whether the work dir has a database: its Data tab shows only then (docs/specs/databases.md). */
let data = $state(false);
async function findData(of: string | null, task: SessionId | null): Promise<void> {
  if (!of) return;
  let found = false;
  try {
    const params = task ? { project: of, session: task } : { project: of };
    found = (await transport.call({ method: "db.list", params })).data.length > 0;
  } catch {
    // An older core: no tab.
  }
  if (mounted && of === project && task === (info?.id ?? null)) data = found;
}
$effect(() => {
  const [of, task] = [project, info?.id ?? null];
  untrack(() => void findData(of, task));
});
/** Whether an agent profiled a command of the task: its Monitor tab then shows the flame graph. */
let profiled = $state(false);
async function findProfiles(task: SessionId | null): Promise<void> {
  let found = false;
  if (task) {
    try {
      found = (await transport.call({ method: "profiles.list", params: { session: task } })).data.profiles.length > 0;
    } catch {
      // An older core: no flame graph.
    }
  }
  if (mounted && task === (info?.id ?? null)) profiled = found;
}
$effect(() => {
  const task = info?.id ?? null;
  untrack(() => void findProfiles(task));
});
$effect(() =>
  transport.onEvent((event) => {
    if (event.type === "profiles.changed" && !profiled) void findProfiles(info?.id ?? null);
  }),
);
/** The task's parts, whose changes and commands the header's switch picks among. */
const parts = $derived(info ? sessions.workers(info.id) : []);
/** The rail's buttons this place has: the project's group (the same at the top on every page), then the task's. */
const groups = $derived(
  railItems(selected, {
    simulator: showsTab(simulator),
    monitor: agentPrefs.showResources || profiled,
    logs,
    data,
  }),
);
const available = $derived([...groups.project, ...groups.task]);
/**
 * Whose the side shows. A task's own files are its changes, so Files (and the simulator) are always the
 * project's; the Coordinator page has no task.
 */
const asked = $derived<"task" | "project">(
  info && side.tab !== "files" && side.tab !== "simulator" ? side.scope : "project",
);
/** A narrow window's rail shows icons only (the `.word` rule below): only then does a tooltip name them. */
const iconsOnly = typeof window.matchMedia === "function" ? new MediaQuery("max-width: 520px") : null;

/** The rail button of what the side shows; none when this place lacks it (Parts after leaving a split task). */
const opened = $derived(railShown(available, side.tab, asked));
/** The buttons the rail shows: those the person did not hide (`hiddenTabs`) and the open one. */
const tabs = $derived(shownTabs(available, hiddenTabs.ids, opened?.id ?? null));
const shownIds = $derived(new Set(tabs.map((t) => t.id)));
// Nothing asked for: a task's own first button (Changes), else the first.
const current = $derived<RailItem | null>(opened ?? tabs.find((t) => t.scope === "task") ?? tabs[0] ?? null);
const tab = $derived<SideTab>(current?.tab ?? "changes");
const scope = $derived<"task" | "project">(opened ? asked : (current?.scope ?? "project"));
/** The task and its parts; a split task's changes are its parts'. */
const task = $derived(info ? [info.id, ...sessions.workers(info.id)] : []);
const count = $derived(changeCount(task, inbox.items));
const changed = $derived(changedSessions(task, inbox.items));

/** The task's changes as the person last saw them on Changes, per task, for this sitting; first sight counts as seen. */
const seenChanges = new SvelteMap<SessionId, string>();
const changesNow = $derived(info ? changesKey(task, inbox.items) : "");
/** The review list read for the task's project: before that, no changes are known to be seen or new. */
const changesKnown = $derived(!!info && inbox.project === info.project && !inbox.loading);
$effect(() => {
  const id = info?.id;
  const key = changesNow;
  const looking = side.open && current?.id === "changes";
  if (!id || !changesKnown) return;
  untrack(() => {
    if (looking || !seenChanges.has(id)) seenChanges.set(id, key);
  });
});
/** A merge, rebase or the like stopped half-way in the project: Git marks it until it is finished. */
let gitStopped = $state<GitOperation | null>(null);
$effect(() => {
  const of = project;
  gitStopped = null;
  if (!of) return;
  let latest = 0;
  const load = (): void => {
    const mine = ++latest;
    transport
      .call({ method: "git.status", params: { project: of } })
      .then((reply) => {
        if (mine === latest) gitStopped = reply.type === "git.status" ? reply.data.operation : null;
      })
      .catch(() => {
        // Not a repository, or the core is gone: nothing to finish.
      });
  };
  load();
  const off = transport.onEvent((event) => {
    if (event.type === "fs.git_changed" && event.data.project === of) load();
  });
  return () => {
    latest = -1;
    off();
  };
});
const running = runningNow(transport);
const terminalsHeld = agentTerminals(transport);
/** The rail's quiet marks besides Agents (owner picked B, 2026-12-08): what runs, what is new, what waits. */
const marks = $derived.by((): Partial<Record<RailId, TabMark>> => {
  const servers = running.servers.filter((s) => s.project === project);
  return railMarks({
    newChanges: changesKnown && !!info && changesNow !== "" && (seenChanges.get(info.id) ?? changesNow) !== changesNow,
    commands:
      terminalsHeld.of(task).length > 0 ||
      task.some((id) => commandRuns(sessions.transcriptOf(id), isBusy(sessions.byId.get(id)?.status ?? null))),
    preview: info
      ? servers.some(
          (s) =>
            (s.work_dir !== null && task.includes(s.work_dir)) ||
            (s.started_by.kind === "agent" && task.includes(s.started_by.session)),
        )
      : servers.length > 0,
    terminal: running.commands.some((c) => terminalProjects.get(c.id) === project),
    simulator: (simulator?.uses.length ?? 0) > 0,
    git: gitStopped,
  });
});
/** Whose changes show: the part the person (or the task's Show changes) picked, else the first that has any. */
const picked = $derived(sidePick.part);
const shown = $derived(picked && changed.includes(picked) ? picked : (changed[0] ?? info?.id ?? null));
const label = $derived(info ? "What this task touches" : "Your project");
/** The task's agents as the core described them, for whose folder Files, Git and Terminal show. */
const partInfos = $derived(parts.flatMap((id) => sessions.byId.get(id) ?? []));
/** The task's agents that work in a folder of their own: the folder switch's choices. */
const ownAgents = $derived(info ? ownFolders(info, partInfos) : []);
/** On the project's Files, Git or Terminal beside a task whose agents have folders of their own: the folder switch shows. */
const folderTab = $derived(
  !!info && scope === "project" && (tab === "files" || tab === "changes" || tab === "terminal") && ownAgents.length > 0,
);
/**
 * Whose folder the project's Files, Git and Terminal show (owner picked A, 2026-12-11): the agent the person
 * looks at, where it works in a folder of its own; else the project's.
 */
const folderOf = $derived(folderAgent(info, partInfos, picked, folderToProject));
const agentFolder = $derived(folderTab ? folderOf : null);
/** Bumped as the agent of the shown folder works, so its files and git are read again. */
const folderVersion = $derived(agentFolder ? (sessions.transcripts.get(agentFolder)?.length ?? 0) : 0);
/** The folder switch: an agent's folder, or the project's (`null`). */
function pickFolder(agent: SessionId | null): void {
  if (!info) return;
  if (agent === null) {
    folderToProject.add(info.id);
    return;
  }
  folderToProject.delete(info.id);
  sidePick.part = agent;
}
// An agent's folder on Terminal: its own tab of the project's terminal, opened once and shown again after.
$effect(() => {
  const agent = agentFolder;
  if (!side.open || tab !== "terminal" || !agent) return;
  untrack(() => openTerminalIn("", { task: agent, own: { title: partName(agent) } }));
});
/** Whose commands the Terminal tab lists: the part picked on Parts or Changes, else the whole task's. */
const commandsOf = $derived(picked && task.includes(picked) ? [picked] : task);
/** Terminals the task's agents type into (`term_open`), shown before their commands unless the person asked for those. */
const terminalsOf = $derived(agentTerminals(transport).of(commandsOf));
let commandsWanted = $state(false);
/** Which of the task's agents the header's switch picks among, on this tab; none where one agent is all there is. */
const switchOn = $derived.by((): "changes" | "commands" | null => {
  if (scope !== "task" || !info) return null;
  if ((tab === "changes" || tab === "files") && changed.length > 1) return "changes";
  if (tab === "terminal" && parts.length > 1 && !info.terminal && !(terminalsOf.length > 0 && !commandsWanted))
    return "commands";
  return null;
});
// Another task opens on its terminals again.
$effect(() => {
  void selected;
  commandsWanted = false;
});

/** The task's review, one per selected task; the dock's decision bar shares what was read through `reviewReads`. */
const review = $derived(shown ? openReview(inbox, shown, (s) => sessions.transcriptOf(s)) : null);
$effect(() => {
  const open = review;
  return () => open?.close();
});

// The task's servers run in its copy; the project's in the checkout.
$effect(() => {
  if (!side.open || tab !== "preview") return;
  const role = info ? sessions.roles.get(info.id) : undefined;
  void servers
    .show(info?.project ?? workspace.project?.id ?? null, role?.kind === "worker" ? (info?.id ?? null) : null)
    .catch(() => {});
});
$effect(() => () => servers.dispose());

/** Set while an agent opens the closed side (its server shown): the focus stays with the person. */
let quiet = false;
// An agent's server opens a closed side beside its task while the person looks at that task; an open side keeps
// what it shows, and the focus stays where it is.
$effect(() =>
  transport.onEvent((event) => {
    const open = workspace.project?.id ?? null;
    const patch =
      shownServer(event, open, workspace.selected, workspace.side) ??
      shownPage(event, open, task, workspace.side) ??
      shownProjectPage(event, open, workspace.selected);
    if (!patch?.open) return;
    quiet = true;
    set(patch);
  }),
);

// The project's Changes, Files and Terminal are the one Code of the window (code/host.svelte.ts): its Git pane,
// its files, or its terminal drawer.
$effect(() => {
  if (!side.open || scope !== "project") return;
  const changes = tab === "changes";
  const files = tab === "files";
  const terminal = tab === "terminal";
  untrack(() => {
    if (changes) workspace.sidebar = "git";
    else if (files && workspace.sidebar === "git") workspace.sidebar = "files";
    else if (terminal && !codeHost.terminalOpen && !agentFolder) void codeHost.showTerminal?.();
  });
});

// On its Terminal tab the project's Code shows only its terminals; leaving the tab hides them (the shells keep
// running), so Ctrl+` and the Terminal tab never disagree about whether the terminal shows.
const terminalShown = $derived(showsTerminal(side, selected));
$effect(() => {
  const shown = terminalShown;
  codeHost.view = shown ? "terminal" : "code";
  if (!shown) return;
  return () =>
    untrack(() => {
      codeHost.view = "code";
      if (codeHost.terminalOpen) codeHost.hideTerminal?.();
    });
});

/** A part's word, for its chip: what waits for the person first, else its state. */
function partWord(id: SessionId): Word {
  const info = sessions.byId.get(id);
  if (!info) return "stopped";
  return word(
    wordStatus(info),
    sessions.reviews.get(id)?.state ?? null,
    needsOf(needs.list, id),
    false,
    false,
    inBackground(info),
  );
}

/** A part by its own name (its task is the one open beside it); the full name shows on hover. */
function partName(id: SessionId): string {
  return sessions.partTitle(id) ?? sessions.name(id);
}

/** A part's full name on hover, with the id agents call it by when its title differs. */
function partHover(id: SessionId): string {
  const role = sessions.roles.get(id);
  const idNote = role?.kind === "worker" && sessions.partTitle(id) !== role.name ? ` (${role.name})` : "";
  const info = sessions.byId.get(id);
  const waits = info ? backgroundWords(info) : null;
  return `${sessions.name(id)}${idNote}${waits ? ` · ${waits}` : ""}`;
}

/** What an agent's turning ring waits for while nobody is on a turn: `Waiting for "Build the app"`. */
function backgroundWords(info: SessionInfo): string | null {
  const what = inBackground(info) ? waitingFor([info]) : null;
  return what ? `Waiting for ${what}` : null;
}

function set(patch: Partial<Side>): void {
  workspace.setSide(patch);
}

/** Expand or collapse (Mod+Shift+Enter); a closed side opens Full. A task's changes keep the pick. */
function widen(): void {
  const width = side.open && side.width === "full" ? "side" : "full";
  if (tab === "changes" && scope === "task") keepChangesWidth(width);
  set({ open: true, width });
}

/**
 * A task's changes opened Full begin on their first file, not on the
 * summary: Full is where the diff gets the room. Once per opening, after
 * the list has loaded; a file the person was on stays.
 */
let firstFile = false;
let firstFor = untrack(() => selected);
$effect.pre(() => {
  // Another task opened while Full stays: its changes begin on their first file too.
  if (selected !== firstFor) {
    firstFor = selected;
    firstFile = true;
  }
  if (side.open && side.width === "full" && tab === "changes" && scope === "task") return;
  firstFile = true;
});
$effect(() => {
  const open = review;
  if (!open || !side.open || side.width !== "full" || tab !== "changes" || scope !== "task") return;
  if (!firstFile || open.list.files.length === 0) return;
  untrack(() => {
    firstFile = false;
    if (open.file === null) open.step(1);
  });
});

/**
 * A rail button: shows its tab, of its task or project; the button of what the open side shows closes it.
 * A task's changes open as wide as from Show changes (changes-width.ts).
 */
let closedByRail = false;
function pick(item: RailItem): void {
  closedByRail = side.open && current?.id === item.id;
  if (closedByRail) set({ open: false, width: "side" });
  else if (item.id === "changes" && !side.open) set({ ...changesSide(), scope: "task" });
  else set({ open: true, tab: item.tab, scope: item.scope });
}

// The file menus' Open in Preview: a project page, outside any task.
$effect(() => handleOpenInPreview((path) => openInPreview(workspace, null, path)));

// Every rail tab from the palette, by its name (round 12, KEY-3): no Tab walk through the side to reach one.
$effect(() => {
  const offs = available.map((item) =>
    registerCommand({
      id: `side.tab.${item.id}`,
      title: `${item.label} in the side`,
      category: "View",
      keywords: ["side", item.scope],
      run: () => {
        if (item.id === "changes" && !side.open) set({ ...changesSide(), scope: "task" });
        else set({ open: true, tab: item.tab, scope: item.scope });
      },
    }),
  );
  return () => {
    for (const off of offs) off();
  };
});

const tabButtons: Partial<Record<RailId, HTMLButtonElement>> = {};
let rail = $state<HTMLElement>();

/** Up and Down (Home, End) move along the rail and show each, as a vertical tab list does. */
function tabKey(event: KeyboardEvent, index: number): void {
  const last = tabs.length - 1;
  const steps: Record<string, number> = {
    ArrowDown: index === last ? 0 : index + 1,
    ArrowUp: index === 0 ? last : index - 1,
    Home: 0,
    End: last,
  };
  const to = steps[event.code];
  const next = to === undefined ? undefined : tabs[to];
  if (!next) return;
  event.preventDefault();
  // Arrows only move along the rail; Enter or Space opens the tab. Opening on
  // each arrow started a shell at Terminal and the next keys went into it.
  tabButtons[next.id]?.focus();
}

/** Where the overlay lies, in window coordinates; measured, so nothing under it is laid out again. */
let slot = $state<HTMLElement>();
let place = $state<{ top: number; right: number; bottom: number; left: number } | null>(null);
$effect(() => {
  const width = side.width;
  const own = slot;
  if (!side.open || width === "side" || !own) {
    place = null;
    return;
  }
  const measure = (): void => {
    const cover = document.querySelector("[data-side-full]");
    const r = cover?.getBoundingClientRect() ?? own.getBoundingClientRect();
    // The rail stays beside it, in reach.
    const by = rail?.getBoundingClientRect();
    place = {
      top: r.top,
      right: window.innerWidth - (by ? Math.min(r.right, by.left - GAP) : r.right),
      bottom: window.innerHeight - r.bottom,
      left: cover ? r.left : 0,
    };
  };
  measure();
  window.addEventListener("resize", measure);
  return () => window.removeEventListener("resize", measure);
});

const ids = $derived(`side-${selected}`);
/** Between the overlay and the rail: the islands' gap. */
const GAP = 8;

/**
 * The focus follows the side the person opens, widens or closes, never one
 * that only came back with another task: opening puts it on the chosen tab,
 * Full on the collapse button in the overlay (and back on expand), closing
 * gives it back to what opened the side, else to "Changes N" in the header.
 * Nothing moves while the focus is elsewhere and stays there, or when what
 * the side opened on took it already.
 */
let over = $state<HTMLElement>();
let opener: HTMLElement | null = null;
/**
 * The opener drawn again while the side was open: its bar redrew it, or put
 * the next step for the same need (Keep after Show changes) in its place.
 */
function drawnAgain(gone: HTMLElement | null): HTMLElement | null {
  const need = gone?.dataset.need;
  const id = gone?.dataset.testid;
  if (need) return document.querySelector<HTMLElement>(`[data-need="${CSS.escape(need)}"]`);
  return id ? document.querySelector<HTMLElement>(`[data-testid="${CSS.escape(id)}"]`) : null;
}

let was = untrack(() => ({ selected, open: side.open, width: side.width, tab, item: current?.id ?? null }));
$effect.pre(() => {
  const now = { selected, open: side.open, width: side.width, tab, item: current?.id ?? null };
  const before = was;
  was = now;
  if (now.selected !== before.selected) return;
  const focus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  // The rail is the side's too; a rail button that closed it keeps the focus.
  const inside = !!focus && (!!slot?.contains(focus) || !!over?.contains(focus) || !!rail?.contains(focus));
  const byRail = closedByRail;
  closedByRail = false;
  // The open side turned to another tab from outside it (Show changes beside Parts): the focus goes with it.
  if (now.open && before.open && now.tab !== before.tab && now.width === before.width) {
    if (inside || !focus || focus === document.body) return;
    opener = focus;
    void tick().then(() => now.item && tabButtons[now.item]?.focus());
    return;
  }
  if (now.open === before.open && now.width === before.width) return;
  if (now.open && !before.open && quiet) {
    quiet = false;
    return;
  }
  if (now.open && !before.open) opener = focus;
  void tick().then(() => {
    const active = document.activeElement;
    const lost = !active || active === document.body;
    // Something the side shows took the focus itself (the terminal Ctrl+` opened): it keeps it.
    const taken = !!active && !lost && (!!slot?.contains(active) || !!over?.contains(active));
    if (now.open && !before.open) {
      if (!taken && now.item) tabButtons[now.item]?.focus();
    } else if (!now.open && !byRail && (inside || lost)) {
      const gone = opener;
      opener = null;
      if (gone?.isConnected) gone.focus();
      // Gone: "Changes N" holds the focus until the bar draws the same need again.
      else focusWhenDrawn(() => drawnAgain(gone), document.querySelector<HTMLElement>('[data-testid="centre-side"]'));
    } else if (now.open && (inside || lost))
      (now.width === "side" ? slot : over)?.querySelector<HTMLElement>("[data-side-close]")?.focus();
  });
});

// Motion (Calm): Half and Full open from where the side was drawn, as a
// mask that grows, so nothing inside is laid out again; going back to Side
// shows at once. Another tab's content fades in.
let drawn: Box | null = null;
let drawnWidth: string | null = null;
$effect(() => {
  const node = over;
  const at = place;
  const width = side.width;
  if (!node || !at) {
    drawn = null;
    drawnWidth = null;
    return;
  }
  untrack(() => {
    const to = node.getBoundingClientRect();
    const from = drawn ?? slot?.getBoundingClientRect();
    // A resized window only measures again: the mask opens when the width changes.
    const widened = width !== drawnWidth;
    drawn = { top: to.top, right: to.right, bottom: to.bottom, left: to.left };
    drawnWidth = width;
    if (from && widened) reveal(node, from, to, getComputedStyle(node).borderRadius);
  });
});
let shownTab = untrack(() => tab);
$effect(() => {
  const now = tab;
  if (now === shownTab) return;
  shownTab = now;
  void tick().then(() => appear((over ?? slot)?.querySelector('[data-testid="side-body"]'), 3));
});

/** Under the overlay nothing is reached: what it covers is inert until it goes. */
$effect(() => {
  const node = over;
  const width = side.width;
  if (!node || width === "side") return;
  const cover = document.querySelector("[data-side-full]");
  const covered: Element[] = [];
  for (let inside: Element = node; inside !== cover && inside.parentElement; inside = inside.parentElement) {
    for (const beside of inside.parentElement.children)
      if (beside !== inside && beside !== rail && !beside.hasAttribute("inert")) {
        beside.toggleAttribute("inert", true);
        covered.push(beside);
      }
    if (inside.parentElement === cover) break;
  }
  return () => {
    for (const element of covered) element.removeAttribute("inert");
  };
});
</script>

<!-- The rail on the window's right edge: the task's buttons, then the project's under a line (variant C). -->
{#snippet railButton(each: RailItem, index: number)}
  {@const on = side.open && each.id === current?.id}
  <button
    type="button"
    role="tab"
    id="{ids}-{each.id}"
    aria-selected={on}
    aria-controls={on ? `${ids}-panel` : undefined}
    tabindex={each.id === current?.id ? 0 : -1}
    data-testid="side-tab-{each.id}"
    bind:this={tabButtons[each.id]}
    onkeydown={(event) => tabKey(event, index)}
    title={iconsOnly?.current ? (on ? `${each.label}: hide` : each.label) : undefined}
    onclick={() => pick(each)}
    ><Icon name={each.icon} /><span class="word">{each.label}</span
    >{#if folderOf && (each.id === "files" || each.id === "git" || each.id === "terminal")}<span
        class="folder-dot"
        aria-hidden="true"
        data-testid="side-folder-{each.id}"
      ></span><span class="visually-hidden">, in {partName(folderOf)}'s copy</span>{/if}{#if !on && marks[each.id]}{@const m = marks[each.id] as TabMark}<span
        class={m === "live" ? "live-dot" : "warm-dot"}
        class:new={m === "new"}
        aria-hidden="true"
        data-testid="side-mark-{each.id}"
        data-mark={m}
      ></span><span class="visually-hidden">, {tabMarkText(each.id, m, gitStopped)}</span>{/if}</button
  >
{/snippet}

{#snippet railBar()}
  {@const task = groups.task.filter((each) => shownIds.has(each.id))}
  {@const project = groups.project.filter((each) => shownIds.has(each.id))}
  <div
    class="rail"
    role="tablist"
    tabindex="-1"
    aria-label="Side"
    aria-orientation="vertical"
    data-testid="side-rail"
    bind:this={rail}
    oncontextmenu={chooseTabs}
    onkeydown={(event) => isMenuKey(event) && chooseTabs(event)}
  >
    <!-- The project's group comes first, so Files, Git and Terminal keep their place on every page (round 12,
         NEW-2); at the foot, with no task group above it, it hung alone at the bottom of the window. -->
    {#if project.length > 0}<span class="cap" aria-hidden="true">Project</span>{/if}
    {#each project as each (each.id)}{@render railButton(each, tabs.indexOf(each))}{/each}
    {#if task.length > 0}
      <span class="cap" class:line={project.length > 0} aria-hidden="true">Task</span>
      {#each task as each (each.id)}{@render railButton(each, tabs.indexOf(each))}{/each}
    {/if}
  </div>
{/snippet}

{#snippet closeButton()}
  <button
    type="button"
    class="btn quiet sm icon"
    title="Hide the side"
    aria-label="Hide the side"
    data-side-close
    onclick={() => set({ open: false, width: "side" })}><Icon name="close" small /></button
  >
{/snippet}


<!-- Whose changes or commands the tab shows, in the header (owner picked A, 2026-12-07): a name and the menu of the task's agents. -->
{#snippet agentSwitch()}
  {#if switchOn === "changes"}
    <AgentSwitch
      label="Changes of"
      agents={changed}
      {shown}
      name={partName}
      hover={partHover}
      word={partWord}
      files={(each) => changeCount([each], inbox.items)}
      onpick={(each) => (sidePick.part = each)}
    />
  {:else if switchOn === "commands"}
    <AgentSwitch
      label="Commands of"
      agents={parts}
      shown={commandsOf.length === 1 ? (commandsOf[0] ?? null) : null}
      all="All agents"
      name={partName}
      hover={partHover}
      word={partWord}
      onpick={(each) => (sidePick.part = each)}
    />
  {:else if folderTab}
    <AgentSwitch
      label="Folder of"
      agents={ownAgents}
      shown={agentFolder}
      all="Project"
      chip
      name={partName}
      hover={partHover}
      word={partWord}
      onpick={pickFolder}
    />
  {/if}
{/snippet}

{#snippet body()}
  <div class="body" role="tabpanel" id="{ids}-panel" aria-labelledby="{ids}-{current?.id}" data-testid="side-body" data-scroll-fallback>
    {#if tab === "changes"}
      {#if scope === "task" && review}<div class="fill"><ReviewTab {review} /></div>{:else if agentFolder && project}<div class="fill"
          ><AgentGit {transport} {project} session={agentFolder} version={folderVersion} /></div
        >{:else}<div
          class="fill"
          data-testid="side-code"
          data-bleed
          {@attach codeHost.node ? codeSlot : undefined}
        ></div>{/if}
    {:else if tab === "files"}
      {#if scope === "task" && shown}<div class="fill task-code-place" data-bleed><TaskCode session={shown} /></div>{:else if agentFolder && project}<div
          class="fill"
        ><AgentFiles {transport} {project} session={agentFolder} version={folderVersion} /></div>{:else}<div
          class="fill"
          data-testid="side-code"
          data-bleed
          {@attach codeHost.node ? codeSlot : undefined}
        ></div>{/if}
    {:else if tab === "terminal"}
      {#if scope === "task" && info}
        {#if info.terminal}
          <div class="fill" data-bleed>
            <!-- Loaded when first shown: xterm stays out of the window's first load. -->
            {#await import("../agents/AgentScreen.svelte") then { default: AgentScreen }}
              <AgentScreen session={info.id} ended={isEnded(info.status)} agent={names.name(info.agent)} />
            {/await}
          </div>
        {:else if terminalsOf.length > 0 && !commandsWanted}
          <div class="fill" data-bleed>
            <AgentTerminalPane sessions={commandsOf} oncommands={() => (commandsWanted = true)} />
          </div>
        {:else}
          <div class="pad">
            {#if terminalsOf.length > 0}<button type="button" class="btn sm quiet" onclick={() => (commandsWanted = false)}
                >Agent terminals</button
              >{/if}
            <AgentCommands messages={commandsOf.flatMap((id) => sessions.transcripts.get(id) ?? [])} />
          </div>
        {/if}
      {:else}
        <div class="fill" data-testid="side-code" data-bleed {@attach codeHost.node ? codeSlot : undefined}></div>
      {/if}
    {:else if tab === "preview"}
      {#if scope === "task" && info}
        <div class="pad"><Preview
            session={info}
            servers={ownServers(info.id, servers.list?.servers ?? null)}
            pages={taskPages(task, inbox.items)}
            onsetup={() => set({ scope: "project" })}
          /></div>
      {:else}
        <div class="pad">
          {#if project}<ProjectPreview {project}><ServersPanel /></ProjectPreview>{:else}<ServersPanel />{/if}
        </div>
      {/if}
    {:else if tab === "logs" && project}
      <div class="pad held"><Logs {project} session={scope === "task" ? (info?.id ?? null) : null} /></div>
    {:else if tab === "data" && project}
      <div class="pad held"><Data {project} session={scope === "task" ? (info?.id ?? null) : null} /></div>
    {:else if tab === "monitor"}
      <div class="pad"><Monitor info={scope === "task" ? info : null} {project} /></div>
    {:else if tab === "simulator" && simulator}
      <div class="pad held"><SimulatorPanel status={simulator} {project} {task} onchanged={() => void findSimulators(project)} /></div>
    {:else if scope === "task" && info}
      <div class="pad"><DidAlone session={info} onlog={() => set({ scope: "project" })} /></div>
    {:else}
      <AuditLog />
    {/if}
  </div>
{/snippet}

{#if side.open}
  <aside class="side" aria-label={label} bind:this={slot} data-testid="side">
    <!-- One line over what the open button shows: its name (the rail's buttons are icons alone), close.
         The project's files have a bar of their own that names them: there close sits at its end. -->
    <div class="head" class:corner={tab === "files" && scope === "project" && !folderTab}>
      <div class="row">
        {#if !(tab === "files" && scope === "project" && !agentFolder)}<h2 class="title name" class:fit={switchOn !== null || folderTab}>
            {current?.label}
          </h2>{/if}{@render agentSwitch()}{@render closeButton()}
      </div>
    </div>
    {#if side.width === "side"}
      {@render body()}
      <!-- Shown only where the side takes the centre's place (a narrow window): the decision stays beside the diff. -->
      {#if dock && info && tab === "changes" && scope === "task"}<div class="dock in-place" data-testid="side-dock">{@render dock()}</div>{/if}
    {/if}
  </aside>
  {#if side.width !== "side" && place}
    <div
      class="over"
      role="dialog"
      aria-label="{info?.title ?? 'Your project'}: {current?.label}"
      data-testid="side-over"
      bind:this={over}
      style:top="{place.top}px"
      style:right="{place.right}px"
      style:bottom="{place.bottom}px"
      style:left="{place.left}px"
    >
      <div class="head">
        <div class="row">
          <button type="button" class="btn quiet sm back" aria-keyshortcuts="Escape" title="Esc" onclick={() => workspace.stepBackSide()}
            >{info ? "Back to the task" : "Back to the Coordinator"}</button
          >
          <h2 class="title" class:fit={switchOn !== null} title={info?.title ?? "Your project"}>{info?.title ?? "Your project"}</h2>
          {@render agentSwitch()}{@render closeButton()}
        </div>
      </div>
      {@render body()}
      {#if dock && info && tab === "changes" && scope === "task"}<div class="dock">{@render dock()}</div>{/if}
    </div>
  {/if}
{/if}

{@render railBar()}

<style>
  .side,
  .over {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--s1);
  }
  /* An island like the list and the centre (its look is set where it is placed, ListShell). */
  .side {
    position: relative;
    flex: 1;
    height: 100%;
    animation: side-in var(--dur-3) var(--ease-out);
  }
  /* Opening, the side comes in 12 px from the right as it fades in. */
  @keyframes side-in {
    from {
      opacity: 0;
      transform: translateX(12px);
    }
  }
  .over {
    position: fixed;
    z-index: 20;
    border: 1px solid var(--separator);
    border-radius: var(--r-md);
    box-shadow: var(--shadow);
  }
  .head {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: var(--sp-1);
    padding: var(--sp-3) var(--pad-panel);
    border-bottom: 1px solid var(--separator);
    container: side-head / inline-size;
  }
  /* The tabs, expand and close keep one line; only the narrowest side wraps the tabs. */
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    row-gap: var(--sp-1);
    gap: var(--gap-ctl);
    min-width: 0;
  }
  /* Close keeps to the right without a spacer: its gap would push close onto a line of its own
     at the side's least width. */
  .side .row > :global([data-side-close]) {
    margin-inline-start: auto;
  }
  /* The way back keeps its words and key; the title gives way. */
  .back {
    flex: none;
  }
  /* Files, Git and Terminal show an agent's folder: a blue dot, so it is never taken for the project. */
  .folder-dot {
    position: absolute;
    top: 3px;
    left: 6px;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent);
  }
  /* The header's agent switch menu opens under the whole line. */
  .side > .head:not(.corner),
  .over > .head {
    position: relative;
  }
  /* Beside the agent switch the title takes its own width, and the switch what is left. */
  .title.fit {
    flex: none;
  }
  .title {
    flex: 1;
    min-width: 0;
    margin: 0;
    overflow: hidden;
    font: var(--t-headline);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  /* Over the files' own bar, at its end; the bar leaves it room (--corner-room). */
  .head.corner {
    position: absolute;
    top: 0;
    right: 0;
    z-index: 1;
    padding: var(--sp-2) var(--sp-2) 0 0;
    border-bottom: 0;
    /* Sized by its buttons: a size container would have no width of its own. */
    container-type: normal;
  }
  .side:has(> .head.corner) {
    --corner-room: calc(2 * var(--ctl-sm) + var(--gap-ctl));
  }
  /* The open button's name heads the side, at the size of the panel titles. */
  .name {
    font: var(--t-headline);
  }
  /* The rail: a column of icon buttons on the window's right edge, outside the islands, kept while the
     side is closed and while it lies over the window. */
  .rail {
    display: flex;
    flex: none;
    flex-direction: column;
    align-items: center;
    gap: var(--sp-1);
    width: 64px;
    min-height: 0;
    padding-block: var(--sp-1);
    overflow-y: auto;
    scrollbar-width: none;
  }
  /* A group's heading reads as a label, not one more button (owner, 2026-12-08): small capitals,
     spaced, quieter than the names under the icons, with room above it and a little under it. */
  .cap {
    margin: var(--sp-2) 0 var(--sp-1);
    color: var(--text-2);
    font: 600 0.5625rem / 0.75rem var(--font);
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .cap.line {
    width: 100%;
    margin-top: var(--sp-3);
    padding-top: var(--sp-3);
    text-align: center;
    border-top: 1px solid var(--separator);
  }
  .rail > [role="tab"] {
    position: relative;
    display: grid;
    flex: none;
    grid-template-rows: 20px auto;
    row-gap: 2px;
    place-items: center;
    width: 58px;
    /* Even room above the icon and under the name: the name never sits on the highlight's edge (owner, 2026-12-08). */
    padding: calc(var(--sp-1) * 1.5) 0;
    color: var(--text-2);
    background: none;
    border: 0;
    border-radius: var(--r-control);
  }
  /* Each tab says its name under its icon: icons alone were guessed at (round 12, NEW-2). */
  .word {
    max-width: 100%;
    overflow: hidden;
    font: 500 0.625rem / 0.875rem var(--font);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* A narrow window keeps the icons only, the names for assistive tech and the tooltip. */
  @media (max-width: 520px) {
    .rail {
      width: 40px;
    }
    .rail > [role="tab"] {
      grid-template-rows: auto;
      width: 32px;
      height: 32px;
      padding: 0;
    }
    .rail > [role="tab"] > .warm-dot {
      right: 4px;
    }
    .rail > [role="tab"] > .live-dot {
      top: 14px;
      right: -4px;
    }
    .word {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
    }
  }
  .rail > [role="tab"]:hover {
    color: var(--text);
    background: var(--btn-h);
  }
  .rail > [role="tab"][aria-selected="true"] {
    color: var(--text);
    background: var(--s1);
    box-shadow: var(--island-ring);
  }
  .rail > [role="tab"] > .warm-dot {
    position: absolute;
    top: 4px;
    right: 15px;
  }
  .warm-dot.new {
    background: var(--accent);
  }
  /* Something runs there now: a small quiet dot at the window's edge, as the Dock marks a running app. */
  .rail > [role="tab"] > .live-dot {
    position: absolute;
    top: 13px;
    right: -3px;
    width: 4px;
    height: 4px;
    background: var(--text-2);
    border-radius: var(--r-pill);
  }
  /* Something on a tab waits for the person: a warm dot on its button, its word read out beside it. */
  .warm-dot {
    flex: none;
    width: 7px;
    height: 7px;
    background: var(--warn);
    border-radius: var(--r-pill);
  }
  .body {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: auto;
  }
  .fill {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }
  /* The project's Code lays itself out by the room it gets here (code/CodeSheet.svelte). */
  [data-testid="side-code"],
  .task-code-place {
    container: code-place / inline-size;
  }
  /*
   * Every tab's content is one of two kinds, so none touches the side's edge:
   * a full-bleed view with panes and gutters of its own (`.fill` with
   * `data-bleed`: code, terminals, diffs), or content in `.pad`, the one
   * container that keeps --pad-panel from the edge (tests/e2e/edges.ts).
   */
  /* Grows to the side's bottom but never shrinks under its content: the body
     scrolls, and the last line keeps its padding from the side's edge. */
  .pad {
    display: flex;
    flex: 1 0 auto;
    flex-direction: column;
    padding: var(--sp-3) var(--pad-panel);
  }
  /* A screen fitted to the side rather than scrolled (the simulator). */
  .pad.held {
    flex: 1 1 0;
    min-height: 0;
  }
  .dock {
    flex: none;
    padding: var(--sp-3) var(--pad-panel) var(--pad-panel);
    border-top: 1px solid var(--separator);
  }
  /* Beside the conversation the task's own dock holds the decision; only where the side has taken its place does this one show. */
  .dock.in-place {
    display: none;
  }
  @container centre-room (max-width: 687px) {
    .dock.in-place {
      display: block;
    }
  }
</style>
