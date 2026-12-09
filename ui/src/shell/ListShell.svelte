<script lang="ts">
// The new window (docs/specs/redesign-list.md, W; ADR 0020 amended): the top
// bar, the list on the left, one thing in the centre (the Coordinator page or
// one task), the side beside it (closed by default, one for the window, as
// wide as the person drags it; Full lies over the window), Settings as the
// only modal window, the palette and notifications.
// It mounts the stores every area reads, one per transport. The window
// never scrolls: each place scrolls on its own. The places are slots that the
// list (L), Coordinator (P), centre (CT) and side (SD) tracks fill; the
// review's decision bar (R2) sits in the task's dock and under its changes
// when the side lies over the window.
import { tick, untrack } from "svelte";
import { agentPrefs } from "../agents/prefs.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { approvalQueue } from "../approvals/queue.svelte";
import BrowserButton from "../browser/BrowserButton.svelte";
import BrowserPane from "../browser/BrowserPane.svelte";
import { sessionBrowsers } from "../browser/browser.svelte";
import TaskCentre from "../centre/TaskCentre.svelte";
import CodeSheet from "../code/CodeSheet.svelte";
import { codeHost } from "../code/host.svelte";
import { registerOpenView } from "../code/open-view";
import OverPage from "../coordinator/OverPage.svelte";
import Page from "../coordinator/Page.svelte";
import QuickBox from "../coordinator/QuickBox.svelte";
import { quickBox } from "../coordinator/quick.svelte";
import { coordinatorThread } from "../coordinator/thread.svelte";
import { persistOpenFiles } from "../editor/open-files.svelte";
import { reviewInbox } from "../inbox/reviews.svelte";
import { escapeInnermost, registerBoardCommand } from "../keys/board-commands";
import { registerCommand } from "../keys/commands";
import Keybindings from "../keys/Keybindings.svelte";
import Announcer from "../kit/Announcer.svelte";
import { appear } from "../kit/motion";
import type { Transport } from "../lib/transport";
import List from "../list/List.svelte";
import { registerMachineCommands } from "../machines/commands";
import LinkBanner from "../machines/LinkBanner.svelte";
import ContextMenu from "../menu/ContextMenu.svelte";
import { tasksPanel } from "../needs/tasks-panel.svelte";
import Notifications from "../notify/Notifications.svelte";
import Outside from "../outside/Outside.svelte";
import Palette from "../palette/Palette.svelte";
import DecisionBar from "../review/DecisionBar.svelte";
import LookModal from "../review/LookModal.svelte";
import { openReview } from "../review/open-review.svelte";
import { splitParts } from "../review/parts";
import { registerSettingsCommands } from "../settings/commands";
import Settings from "../settings/Settings.svelte";
import { settingsWindow } from "../settings/window.svelte";
import SheetHost from "../sheet/SheetHost.svelte";
import { registerViewSheets } from "../sheet/views";
import { showsTerminal } from "../side/model";
import { sidePick } from "../side/pick.svelte";
import Side from "../side/Side.svelte";
import { registerStatsCommands } from "../stats/commands";
import QuickLook from "../viewers/QuickLook.svelte";
import { Connection } from "./connection.svelte";
import { provideOvra } from "./context";
import FrameRate from "./FrameRate.svelte";
import { registerGoBack } from "./go-back.svelte";
import Icon from "./Icon.svelte";
import { rememberedProject, rememberProject, restoreProject } from "./last-project";
import { layout, shown, togglePart } from "./layout.svelte";
import { listDrawer } from "./list-drawer.svelte";
import { openProjects, showProject } from "./open-projects.svelte";
import { clampPanel, loadPanelSize, PANEL_EDGE, PANEL_GAP, PANEL_LEAD, savePanelSize } from "./row-panel";
import Splitter from "./Splitter.svelte";
import SwipeHint from "./SwipeHint.svelte";
import { reportShown } from "./shown.svelte";
import {
  CENTRE_MIN,
  dragList,
  FOLD_MS,
  HANDLE,
  LIST_MIN,
  listMax,
  loadSplit,
  RAIL_W,
  SIDE_MIN,
  type Split,
  saveSplit,
  sideMax,
  sideShare,
} from "./split";
import TopBar from "./TopBar.svelte";
import WindowState from "./WindowState.svelte";
import { type Side as SideState, type SideTab, type TaskTab, Workspace } from "./workspace.svelte";
import { registerZoomCommands, windowZoom } from "./zoom.svelte";

let { transport, workspace = new Workspace() }: { transport: Transport; workspace?: Workspace } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
// The stores every area reads, one per transport.
// svelte-ignore state_referenced_locally
approvalQueue(transport);
// svelte-ignore state_referenced_locally
const reviews = reviewInbox(transport);
// The open project's reviews: the list, the Needs you count and every task's changes read them.
$effect(() => {
  const project = workspace.project?.id ?? null;
  untrack(() => void reviews.show(project).catch(() => {}));
});

$effect(() => persistOpenFiles(transport, workspace));

// The window's size (Settings > General): the app zooms its webview; a browser tab keeps its own zoom.
$effect(() => {
  const level = windowZoom.level;
  untrack(() => void transport.setZoom?.(level).catch(() => {}));
});

// The window opens the project it had before a reload; until that is decided, nothing is forgotten.
let restoring = $state(rememberedProject() !== null);
$effect(() =>
  untrack(() => {
    void restoreProject(transport, workspace).finally(() => {
      restoring = false;
    });
  }),
);
$effect(() => {
  const id = workspace.project?.id ?? null;
  untrack(() => {
    if (id || !restoring) rememberProject(id);
  });
});

// Every open project is a block in the list (docs/specs/several-projects.md):
// the window's project joins when it opens; closing it takes its block out,
// and the next block's project becomes the window's, until none is left.
const blocks = openProjects();
// svelte-ignore state_referenced_locally
const restored = blocks.restore(transport);
// The phone lists what this window shows.
// svelte-ignore state_referenced_locally
reportShown(
  transport,
  blocks,
  agentSessions(transport),
  // Once each block's tasks are read, so the tasks it archived are known too.
  restored.then(() => Promise.allSettled(blocks.list.map((p) => agentSessions(transport).show(p.id)))),
);
let shownProject: string | null = null;
$effect(() => {
  const project = workspace.project;
  untrack(() => {
    const was = shownProject;
    shownProject = project?.id ?? null;
    if (project) {
      blocks.join(project);
      return;
    }
    if (!was || restoring) return;
    const next = blocks.close(was);
    if (next) void showProject(transport, workspace, next.id).catch(() => {});
  });
});

// Every project opens on the Coordinator, unless a task of it was opened with it (a row of another block).
$effect(() => {
  const id = workspace.project?.id;
  untrack(() => {
    const open = workspace.selected;
    if (open === "coordinator" || agentSessions(transport).byId.get(open)?.project !== id) workspace.openCoordinator();
  });
});

// A part opens beside its task (docs/specs/several-projects.md, S3): the task
// in the centre, the part's conversation on the side's Parts tab. A toast, a
// Needs you row, Next, its row in the list or a link that opens a part comes
// here. Switched to "in the middle" (the task's menu in the list), the part
// stays in the centre, its header's chevron back to its task.
$effect(() => {
  const open = workspace.selected;
  if (open === "coordinator" || agentPrefs.agentsOpen === "middle") return;
  // Opened in the centre this once, from its row's menu.
  if (sidePick.centre === open) return;
  untrack(() => {
    sidePick.centre = null;
  });
  const role = sessions.roles.get(open);
  const lead = role?.kind === "worker" ? role.coordinator : null;
  if (!lead || !sessions.byId.has(lead)) return;
  untrack(() => {
    sidePick.part = open;
    workspace.openTask(lead);
    workspace.setSide({ open: true, tab: "parts", scope: "task" });
  });
});

// The areas shared with the board still open sheets (a task on a tab, the
// project's Code); this window has none of those, so it shows the same thing
// in its own places: the task in the centre with its side on that tab, the
// Code in the side, as wide as it was. Earlier tasks and the small views
// take the centre until a task or the Coordinator is picked.
const SIDE_TAB: Partial<Record<TaskTab, { tab: SideTab; scope?: "task" }>> = {
  review: { tab: "changes" },
  code: { tab: "changes", scope: "task" },
  preview: { tab: "preview" },
  terminal: { tab: "terminal" },
};
$effect(() => {
  const sheet = workspace.place.sheet;
  if (sheet?.kind !== "task" && sheet?.kind !== "code") return;
  untrack(() => {
    workspace.place.sheet = null;
    workspace.back = null;
    if (sheet.kind === "code") {
      const tab = workspace.sidebar === "git" ? "changes" : "files";
      // The side keeps its width: Search or Git picked in it, or their keys, never widen it.
      workspace.setSide({ open: true, tab, scope: "project" });
      return;
    }
    // A part shows beside its task (docs/specs/several-projects.md, S3): its conversation on Parts, else the tab.
    if (sheet.part && sheet.part !== sheet.session && agentPrefs.agentsOpen === "middle") {
      workspace.openTask(sheet.part);
      return;
    }
    if (sheet.part && sheet.part !== sheet.session) sidePick.part = sheet.part;
    workspace.openTask(sheet.session);
    // A part's conversation and its decision are both on Parts.
    const onParts =
      !!sheet.part && sheet.part !== sheet.session && (sheet.tab === "review" || sheet.tab === "conversation");
    const side = onParts ? { tab: "parts" as const, scope: "task" as const } : SIDE_TAB[sheet.tab];
    if (side) workspace.setSide({ open: true, ...side });
  });
});
// The terminal's one place is the side's Terminal tab on the project. Opened from anywhere (Ctrl+`, New
// terminal), the side moves to it; hidden there (Ctrl+` again, its last shell closed), the side goes back to
// what it showed before, or closes. A drawer the project reopens as it was left moves nothing.
let terminalWas = codeHost.terminalOpen;
let settled = false;
/** What the side showed before the terminal took it. */
let beforeTerminal: SideState | null = null;
$effect(() => {
  void workspace.project?.id;
  settled = false;
  const timer = setTimeout(() => {
    settled = true;
    // A drawer the project reopened as it was left, while the side shows something else: it hides, so a
    // terminal is open only where it shows and Ctrl+` brings it back into view.
    if (codeHost.terminalOpen && !showsTerminal(workspace.side, workspace.selected)) codeHost.hideTerminal?.();
  });
  return () => clearTimeout(timer);
});
$effect(() => {
  const open = codeHost.terminalOpen;
  untrack(() => {
    const was = terminalWas;
    terminalWas = open;
    const shown = showsTerminal(workspace.side, workspace.selected);
    if (open && !was && settled && !shown) {
      beforeTerminal = workspace.side;
      workspace.setSide({ open: true, tab: "terminal", scope: "project" });
    } else if (!open && was && shown) {
      const back = beforeTerminal;
      beforeTerminal = null;
      workspace.setSide(back?.open ? back : { open: false });
    } else if (!open) beforeTerminal = null;
  });
});
// A file opened from the terminal (a path Ctrl+clicked in its output) or anywhere else while the side shows only
// the terminals: the side goes to Files, where the editor shows it.
$effect(() => {
  void workspace.openPath;
  void workspace.gitDiff;
  untrack(() => {
    if (settled && showsTerminal(workspace.side, workspace.selected)) workspace.setSide({ tab: "files" });
  });
});
/** Earlier tasks or a small view, shown in the centre instead of the selection. */
const centreSheet = $derived.by(() => {
  const sheet = workspace.place.sheet;
  return sheet?.kind === "earlier" || sheet?.kind === "view" ? sheet : null;
});
const connection = new Connection();
$effect(() => untrack(() => connection.watch(transport)));

// Another task or the Coordinator in the centre: it fades in, its body
// rising a few pixels (Calm motion; nothing under reduced motion).
let centreMain = $state<HTMLElement>();
let shownPlace = untrack(() => workspace.selected);
$effect(() => {
  const now = workspace.selected;
  if (now === shownPlace) return;
  shownPlace = now;
  void tick().then(() => {
    const centre = centreMain?.querySelector('[data-testid="centre"]');
    if (!centre) return appear(centreMain);
    // Each part fades once: the header and the dock in place, the body rising.
    appear(centre.firstElementChild);
    appear(centre.querySelector('[data-testid="centre-body"]'), 4);
    appear(centre.querySelector('[data-testid="centre-dock"]'));
  });
});
/** What takes the whole window instead of the list and centre, if anything. */
const whole = $derived(
  connection.status === "refused"
    ? "refused"
    : connection.status === "closed"
      ? "lost"
      : !workspace.project && !restoring && connection.status === "open"
        ? "start"
        : null,
);

const side = $derived(workspace.side);
/** Which of the list, the conversation and the side show (layout.svelte.ts, the top bar's three buttons). */
const parts = $derived(shown(workspace));
$effect(() => registerBoardCommand("layout.list", () => togglePart(workspace, "list")));
$effect(() => registerBoardCommand("layout.centre", () => togglePart(workspace, "centre")));
// The side closed however it was (its own button, Esc): the conversation comes back with it.
$effect(() => {
  if (side.open || layout.centre) return;
  layout.centre = true;
  layout.save();
});

/**
 * While the conversation is hidden beside the list, a row opens its task's
 * conversation in a panel next to that row (owner, 2026-12-06): the side
 * stays as it was, the window behind dims a little, another row moves the
 * panel there, Esc or a press elsewhere closes it, and its corner and edges
 * resize it, remembered (row-panel.ts). `top` is the panel's top and `mid`
 * the row's middle, both in the places' box.
 */
let rowPanel = $state<{ top: number; left: number; mid: number } | null>(null);
let panelSize = $state(loadPanelSize());
let panelEl: HTMLElement | null = $state(null);
let placesHeight = $state(0);
$effect(() => {
  if (!parts.list || parts.centre) rowPanel = null;
});

function openRowPanel(event: MouseEvent): void {
  if (parts.centre || !places || !listEl) return;
  const row = (event.target as Element).closest<HTMLElement>("[data-row]");
  if (!row || row.dataset.row?.startsWith("done:")) return;
  const box = places.getBoundingClientRect();
  const r = row.getBoundingClientRect();
  const mid = r.top - box.top + r.height / 2;
  const height = Math.min(panelSize.h, box.height - PANEL_EDGE);
  rowPanel = {
    top: Math.max(0, Math.min(mid - PANEL_LEAD, box.height - height - PANEL_EDGE)),
    left: listEl.getBoundingClientRect().right - box.left + PANEL_GAP,
    mid,
  };
  void tick().then(() => panelEl?.querySelector<HTMLElement>("textarea, [contenteditable], button")?.focus());
}

function closeRowPanel(): boolean {
  if (!rowPanel) return false;
  rowPanel = null;
  return true;
}

// A press anywhere but the panel or a list row closes it; a row moves it (openRowPanel).
$effect(() => {
  if (!rowPanel) return;
  const away = (event: PointerEvent) => {
    const target = event.target instanceof Element ? event.target : null;
    if (!target || panelEl?.contains(target) || listEl?.contains(target)) return;
    if (target.closest("[role=menu], [role=dialog], .popover")) return;
    rowPanel = null;
  };
  document.addEventListener("pointerdown", away, true);
  return () => document.removeEventListener("pointerdown", away, true);
});

/** Drags the panel's corner or an edge; the size is kept for the next time. */
function resizePanel(event: PointerEvent, axis: "x" | "y" | "xy"): void {
  if (!panelEl || !places) return;
  event.preventDefault();
  const handle = event.currentTarget as HTMLElement;
  handle.setPointerCapture(event.pointerId);
  const start = { x: event.clientX, y: event.clientY, w: panelEl.offsetWidth, h: panelEl.offsetHeight };
  const room = {
    w: places.clientWidth - panelEl.offsetLeft - PANEL_EDGE,
    h: places.clientHeight - panelEl.offsetTop - PANEL_EDGE,
  };
  const move = (e: PointerEvent) => {
    panelSize = clampPanel(
      {
        w: axis === "y" ? start.w : start.w + e.clientX - start.x,
        h: axis === "x" ? start.h : start.h + e.clientY - start.y,
      },
      room,
    );
  };
  const up = () => {
    handle.removeEventListener("pointermove", move);
    handle.removeEventListener("pointerup", up);
    savePanelSize(panelSize);
  };
  handle.addEventListener("pointermove", move);
  handle.addEventListener("pointerup", up);
}
// svelte-ignore state_referenced_locally
const sessions = agentSessions(transport);
// svelte-ignore state_referenced_locally
const threads = coordinatorThread(transport);
/** The Coordinator row's quiet line: new replies, a kept draft, or what to do. */
const coordinator = $derived(workspace.project ? threads.status(workspace.project.id) : undefined);
/** The selected task's review, for the decision bar under its changes when the side lies over the window. */
const review = $derived.by(() => {
  const session = workspace.selected;
  return session === "coordinator"
    ? null
    : openReview(reviews, session, (s) => sessions.transcriptOf(s), splitParts(sessions, reviews, session));
});
$effect(() => {
  const open = review;
  return () => open?.close();
});
let places: HTMLElement | null = null;
let listEl: HTMLElement | null = $state(null);

$effect(() => listDrawer.watch());
// The drawer takes the focus when it opens; choosing a task closes it.
$effect(() => {
  if (!listDrawer.open) return;
  void tick().then(() => listEl?.querySelector<HTMLElement>('[aria-current="page"], button, a[href]')?.focus());
});
$effect(() => {
  void workspace.selected;
  untrack(() => listDrawer.close());
});

/** Closes the drawer and gives the focus back to its button. */
function closeDrawer(): void {
  const back = listEl?.contains(document.activeElement);
  listDrawer.close();
  if (back) void tick().then(() => document.querySelector<HTMLElement>('[data-testid="list-drawer-button"]')?.focus());
}

/**
 * The widths the person dragged (shell/split.ts): the handle between the list
 * and the centre, and the one between the conversation and the side while it
 * sits beside it. A double click goes back to the layout's own width.
 */
let split = $state<Split>(loadSplit());
$effect(() => saveSplit($state.snapshot(split)));
let listWidth = $state(0);
let centreWidth = $state(0);
let mainWidth = $state(0);
const listRoom = $derived(listWidth + HANDLE + centreWidth);
const sideWidth = $derived(Math.max(0, centreWidth - mainWidth - HANDLE));
const sideBeside = $derived(side.open && side.width === "side");
// Folding to the glyphs and back glides (owner, 2026-12-06): the list's
// column eases between its widths for one beat each time it crosses the
// snap; plain dragging keeps following the pointer.
const railed = $derived(split.list === "rail");
let folding = $state(false);
let wasRailed: boolean | null = null;
$effect(() => {
  const now = railed;
  if (wasRailed === null || wasRailed === now) {
    wasRailed = now;
    return;
  }
  wasRailed = now;
  folding = true;
  const done = setTimeout(() => (folding = false), FOLD_MS);
  return () => clearTimeout(done);
});

// svelte-ignore state_referenced_locally
const browsers = sessionBrowsers(transport);
// The agent browser (Agent browser, Mod+Shift+B, or Try it) lies over the centre until hidden; going to another
// task, the Coordinator or a sheet hides it.
let leftAt: unknown[] | null = null;
$effect(() => {
  const at = [workspace.selected, workspace.place.sheet];
  untrack(() => {
    if (leftAt && (leftAt[0] !== at[0] || leftAt[1] !== at[1])) browsers.shown = false;
    leftAt = at;
  });
});

/**
 * A focus lost to the page lands on the centre's title: the control that had
 * it went with the centre it was in (a Started line's Open), or the Mod+N
 * box closed with nothing to give it back to. Not on the window's first
 * draw, where the Coordinator page puts it in its own box.
 */
function catchFocus(): void {
  void tick().then(() => {
    const now = document.activeElement;
    if (now && now !== document.body) return;
    places?.querySelector<HTMLElement>('[data-testid="centre"] h2[tabindex="-1"]')?.focus();
  });
}
let drawn = false;
$effect(() => {
  void workspace.selected;
  const open = quickBox.open;
  untrack(() => {
    if (drawn && !open) catchFocus();
    drawn = true;
  });
});

/**
 * Esc closes the innermost thing of the window, unless Settings, the palette,
 * a popover or a modal question (an unsaved file's) is over it: the question's
 * own cancel comes from this key, so it must not be taken.
 */
function onEscape(event: KeyboardEvent): void {
  if (event.code !== "Escape" || event.defaultPrevented) return;
  if (settingsWindow.open || workspace.paletteOpen || !places || places.closest("[inert]")) return;
  if (document.querySelector("dialog:modal")) return;
  if (escapeInnermost(workspace, () => quickBox.close() || closeRowPanel())) event.preventDefault();
}

$effect(() => {
  // On the window, after the document: a part that closes its own thing on
  // Esc (a diff tab, a menu) takes it first and marks it handled.
  window.addEventListener("keydown", onEscape);
  const off = [
    registerSettingsCommands(),
    registerMachineCommands(),
    registerViewSheets(workspace),
    registerOpenView(workspace),
    registerStatsCommands(workspace),
    registerZoomCommands(!!transport.setZoom),
    registerGoBack(workspace, {
      shows: (view) =>
        blocks.list.some((p) => p.id === view.project) &&
        (view.selected === "coordinator" || sessions.byId.has(view.selected)),
      showProject: (project) => showProject(transport, workspace, project),
    }),
    registerCommand({
      id: "agents.history",
      title: "Earlier tasks",
      category: "Agents",
      keywords: ["history", "archived", "past tasks", "search", "resume", "continue"],
      run: () => workspace.openSheet({ kind: "earlier" }),
    }),
  ];
  return () => {
    window.removeEventListener("keydown", onEscape);
    for (const unregister of off) unregister();
  };
});
</script>

<Keybindings />
<!-- Registers Agent browser (Mod+Shift+B); the pane shows in the centre. -->
<BrowserButton trigger={false} />
<div class="list-shell" data-testid="list-shell">
  <SwipeHint />
  {#if transport.remote}<LinkBanner remote={transport.remote} />{/if}
  <TopBar />
  <div
    class="places"
    inert={!!whole}
    data-side-full
    class:folding
    class:no-list={!layout.list && side.width !== "full"}
    class:quiet-pick={!parts.centre && !rowPanel}
    bind:clientHeight={placesHeight}
    bind:this={places}
    style:--list-w={split.list === null
      ? undefined
      : split.list === "rail"
        ? `${RAIL_W}px`
        : `max(${LIST_MIN}px, min(${split.list}px, 100% - ${CENTRE_MIN + HANDLE}px))`}
  >
    {#if workspace.project}
      <!-- The list (track L); the Coordinator row's status comes from P once it lands. -->
      <div
        class="list island"
        id="task-list-drawer"
        class:drawer-open={listDrawer.open}
        bind:clientWidth={listWidth}
        bind:this={listEl}
        onclick={(e) => {
          // A row chosen, even the one open already: the drawer gives the centre back.
          if (listDrawer.open && (e.target as Element).closest("[data-row]")) listDrawer.close();
          else openRowPanel(e);
        }}
        onkeydown={(e) => {
          if (e.code === "Escape" && listDrawer.open) {
            e.stopPropagation();
            closeDrawer();
          }
        }}
      >
        <!-- While the Needs you panel holds the tasks (side over the window), the list is drawn there, not twice. -->
        {#if !tasksPanel.open}<List {coordinator} rail={split.list === "rail" && !listDrawer.narrow} />{/if}
      </div>
      <div class="handle" data-testid="list-handle">
        <Splitter
          label="Resize the task list"
          width={listWidth}
          min={RAIL_W}
          max={listMax(listRoom)}
          edge="left"
          onresize={(width) => (split.list = dragList(width, listRoom))}
          onreset={() => (split.list = null)}
        />
      </div>
      <div
        class="centre"
        inert={listDrawer.open}
        class:with-side={side.open}
        class:no-main={!parts.centre && sideBeside}
        class:beside={sideBeside}
        class:sized={sideBeside && parts.centre && split.side !== null}
        style:--side-share={split.side ?? undefined}
        bind:clientWidth={centreWidth}
      >
        <main
          bind:clientWidth={mainWidth}
          class="centre-main"
          aria-label={centreSheet || browsers.shown ? undefined : workspace.selected === "coordinator" ? "Coordinator" : "Task"}
          data-testid="centre-place"
          bind:this={centreMain}
        >
          {#if tasksPanel.open || rowPanel}
            <!-- The panel draws the open task's page over the side; under the side it would be a second one. -->
          {:else if browsers.shown}
            <BrowserPane />
          {:else if centreSheet}
            <SheetHost target={centreSheet} />
          {:else if workspace.selected === "coordinator" && workspace.over}
            <OverPage over={workspace.over.key} name={workspace.over.name} />
          {:else if workspace.selected === "coordinator"}
            <Page />
          {:else}
            <TaskCentre session={workspace.selected} />
          {/if}
        </main>
        {#if sideBeside}
          <div class="handle" data-testid="side-handle">
            <Splitter
              label="Resize the side"
              width={sideWidth}
              min={SIDE_MIN}
              max={sideMax(centreWidth)}
              edge="right"
              onresize={(width) => (split.side = sideShare(width, centreWidth))}
              onreset={() => (split.side = null)}
            />
          </div>
        {/if}
        <!-- The side (track SD): nothing while closed; Full lies over the list and the centre. -->
        <Side>
          {#snippet dock()}
            <!-- The dock's bar under the task keeps Mod+Shift+K; this copy comes and goes with the widened side. -->
            {#if review}<DecisionBar
                {review}
                {sessions}
                keys={false}
                onshow={() => workspace.setSide({ tab: "changes" })}
              />{/if}
          {/snippet}
        </Side>
      </div>
    {/if}
    {#if rowPanel}
      <div class="dim" aria-hidden="true"></div>
      <div
        class="row-panel"
        role="dialog"
        aria-label="Conversation"
        data-testid="row-panel"
        bind:this={panelEl}
        style:top="{rowPanel.top}px"
        style:left="{rowPanel.left}px"
        style:width="{panelSize.w}px"
        style:height="{Math.min(panelSize.h, placesHeight - PANEL_EDGE)}px"
      >
        <span class="tip" aria-hidden="true" style:top="{rowPanel.mid - rowPanel.top - 6}px"></span>
        <div class="talk-head">
          <button
            type="button"
            class="btn quiet sm"
            data-testid="row-panel-show"
            onclick={() => {
              rowPanel = null;
              togglePart(workspace, "centre");
            }}><Icon name="conversation" small /><span>Show in the centre</span></button
          >
          <button type="button" class="btn quiet sm icon" aria-label="Close" title="Close (Esc)" onclick={() => (rowPanel = null)}
            ><Icon name="close" small /></button
          >
        </div>
        {#key workspace.selected}
          <div class="talk">
            {#if workspace.selected === "coordinator" && workspace.over}<OverPage
                over={workspace.over.key}
                name={workspace.over.name}
              />{:else if workspace.selected === "coordinator"}<Page />{:else}<TaskCentre session={workspace.selected} />{/if}
          </div>
        {/key}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="grow-x" onpointerdown={(e) => resizePanel(e, "x")}></div>
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="grow-y" onpointerdown={(e) => resizePanel(e, "y")}></div>
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="grow" title="Drag to resize" onpointerdown={(e) => resizePanel(e, "xy")}></div>
      </div>
    {/if}
  </div>
  <!-- A file from a conversation while the side is closed, over the window (viewers/peek.svelte.ts). -->
  <QuickLook />
  <LookModal />
  <!-- The project's one Code: kept while the side is closed; the side's Files tab shows it in place. -->
  {#if workspace.project}
    <div class="code-home" hidden bind:this={codeHost.home}>
      <div class="code" bind:this={codeHost.node}><CodeSheet /></div>
    </div>
  {/if}
  {#if whole}
    <div class="whole"><WindowState kind={whole} wasOpen={connection.wasOpen} /></div>
  {/if}
  {#if settingsWindow.open}<Settings />{/if}
  <!-- Mod+N: "Tell the Coordinator" over the current task (track P). -->
  <QuickBox />
  <Notifications />
  <Outside />
  <ContextMenu />
  {#if workspace.paletteOpen}<Palette />{/if}
  <!-- The window's one live region: the Needs you count, "Started …" lines, Undo lines. -->
  <Announcer />
  {#if agentPrefs.frameRate}<FrameRate />{/if}
</div>

<style>
  .list-shell {
    --list-w: 288px;
    /* The centre's text column while the side is open: the reading width
       (docs/design/tokens.md) where the window has room for both. */
    --col-w: var(--read-w);
    --side-min: 320px;
    position: relative;
    display: grid;
    grid-template-rows: auto auto minmax(0, 1fr);
    height: 100%;
    overflow: clip;
    background: var(--s0);
  }
  .list-shell > :global(header) {
    grid-row: 2;
  }
  @media (max-width: 1600px) {
    .list-shell {
      --col-w: 640px;
    }
  }
  @media (max-width: 1360px) {
    .list-shell {
      --list-w: 272px;
      --col-w: 520px;
    }
  }
  @media (max-width: 1180px) {
    .list-shell {
      --list-w: 256px;
    }
  }
  /* The start screen and connection pages lie in the same cell as the places, not in a column beside them. */
  .places {
    position: relative;
    grid-row: 3;
    grid-column: 1;
    display: grid;
    /* The list, the handle in the gap between the islands, the centre. */
    grid-template-columns: var(--list-w) var(--gap-island) minmax(0, 1fr);
    min-height: 0;
    padding: 0 var(--gap-island) var(--gap-island);
  }
  /* The list hidden (the top bar's list button, Mod+B): the centre takes its room. */
  .places.no-list {
    grid-template-columns: 0 0 minmax(0, 1fr);
  }
  .places.no-list > .list,
  .places.no-list > .handle {
    display: none;
  }
  /* Without the list and its handle in the flow, the centre would fall into the first, 0 px column. */
  .places.no-list > .centre {
    grid-column: 3;
  }
  /* The conversation hidden beside the list: the side takes the centre's room. */
  .centre.no-main > .centre-main,
  .centre.no-main > .handle {
    display: none;
  }
  .centre.no-main > :global(.side) {
    flex: 1 1 auto;
  }
  /* A row's conversation while the centre is hidden: above the side, raised, pointing at its row. */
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
  .row-panel {
    position: absolute;
    z-index: 30;
    display: flex;
    flex-direction: column;
    min-width: 0;
    background: var(--menu);
    border-radius: var(--r-lg);
    box-shadow:
      var(--shadow),
      inset 0 0 0 1px var(--separator);
    transition: top var(--dur-3) var(--ease-out);
    animation: panel-in var(--dur-2) var(--ease-out);
  }
  @keyframes panel-in {
    from {
      opacity: 0;
      transform: translateX(-6px);
    }
  }
  .tip {
    position: absolute;
    left: -6px;
    width: 12px;
    height: 12px;
    background: var(--menu);
    transform: rotate(45deg);
    box-shadow: -1px 1px 0 var(--separator);
    transition: top var(--dur-3) var(--ease-out);
  }
  .talk-head {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: space-between;
    padding: var(--sp-2);
    border-bottom: 1px solid var(--separator);
  }
  .talk {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    overflow: hidden;
    border-radius: 0 0 var(--r-lg) var(--r-lg);
    animation: talk-in var(--dur-2) var(--ease-out);
  }
  @keyframes talk-in {
    from {
      opacity: 0;
    }
  }
  /* The side is beside it already: the page's own side toggle would only fold it away under the panel. */
  .talk :global([data-testid="centre-side"]) {
    display: none;
  }
  .grow-x,
  .grow-y,
  .grow {
    position: absolute;
    touch-action: none;
  }
  .grow-x {
    top: var(--sp-12);
    right: -3px;
    bottom: 18px;
    width: 7px;
    cursor: ew-resize;
  }
  .grow-y {
    right: 18px;
    bottom: -3px;
    left: 0;
    height: 7px;
    cursor: ns-resize;
  }
  .grow {
    right: 0;
    bottom: 0;
    width: 18px;
    height: 18px;
    cursor: nwse-resize;
  }
  /* While the conversation is hidden, a row looks chosen only while its panel is open. */
  .places.quiet-pick .list :global([data-row][aria-current="page"]:not(:hover)) {
    background: transparent;
  }
  .places.quiet-pick .list :global(.ghost) {
    display: none;
  }
  .places.folding {
    transition: grid-template-columns var(--dur-3) var(--ease-out);
  }
  /* A narrow window (DRAWER_BELOW, list-drawer.svelte.ts): the centre takes
     the whole width; the list lies over it as a drawer while open. */
  @media (max-width: 760px) {
    .places {
      grid-template-columns: 0 0 minmax(0, 1fr);
    }
    .places > .list:not(.drawer-open),
    .places > .handle {
      display: none;
    }
    .places > .list.drawer-open {
      position: absolute;
      z-index: 5;
      top: 0;
      bottom: var(--gap-island);
      left: var(--gap-island);
      width: min(320px, calc(100% - 2 * var(--gap-island)));
      box-shadow: var(--shadow);
    }
    .places > .centre {
      grid-column: 3;
    }
  }
  /* The three islands (list, centre, side) look the same: one surface, one
     radius, one ring (a hairline, and in the light theme a breath of shadow),
     so none sits higher than another. */
  .island,
  .centre-main,
  .centre > :global(.side) {
    min-width: 0;
    min-height: 0;
    overflow: clip;
    background: var(--s1);
    border-radius: var(--r-lg);
    box-shadow: var(--island-ring);
  }
  .island {
    display: flex;
    flex-direction: column;
  }
  .centre {
    container: centre-room / inline-size;
    display: flex;
    gap: var(--gap-island);
    min-width: 0;
    min-height: 0;
  }
  /* Beside the conversation the side's handle is the gap. */
  .centre.beside {
    gap: 0;
  }
  .handle {
    flex: none;
    width: var(--gap-island);
    min-height: 0;
  }
  .centre-main {
    flex: 1;
    display: flex;
    flex-direction: column;
  }
  /* With the side open the centre keeps its reading width while it can and
     gives way first; the side never gets narrower than its tabs need. */
  .with-side .centre-main {
    flex: 0 1 calc(var(--col-w) + 2 * var(--pad-panel));
  }
  .centre > :global(.side) {
    min-width: var(--side-min);
  }
  /* A dragged side keeps its share of the room; the conversation keeps its least. With the conversation
     hidden there is nothing to share with: the side fills the room (no-main), whatever was dragged. */
  .sized .centre-main {
    flex: 1 1 0;
    min-width: min(360px, max(0px, 100% - var(--side-min) - var(--gap-island)));
  }
  .centre.sized > :global(.side) {
    flex: 0 1 calc(var(--side-share) * 100%);
  }
  /* Where the conversation and the side cannot both keep their least widths
     (split.ts: CENTRE_MIN + HANDLE + SIDE_MIN = 688 px), the side takes the
     centre's place while it is open, instead of squeezing the conversation to
     a sliver; hiding it brings the conversation back. */
  @container centre-room (max-width: 687px) {
    .beside > .centre-main,
    .beside > .handle {
      display: none;
    }
    .centre.beside > :global(.side) {
      flex: 1 1 auto;
    }
  }
  /* The selected tab or segment is a filled capsule, never an underline. */
  .places :global([role="tab"]) {
    border-bottom-color: transparent;
  }
  .code {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  /* Over the list and centre, which stay as they were under it. */
  .whole {
    z-index: 2;
    grid-row: 3;
    grid-column: 1;
    min-height: 0;
    background: var(--s0);
  }
  @media (forced-colors: active) {
    .island,
    .centre-main,
    .centre > :global(.side) {
      border: 1px solid CanvasText;
    }
  }
</style>
