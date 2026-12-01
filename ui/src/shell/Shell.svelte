<script lang="ts">
// The window's frame (docs/specs/quiet-style.md): the title bar, the icon
// rail, the rail's panel and Agents on either side of the main area, and a
// quiet status bar. The side panels resize, hide and swap sides
// (layout.svelte.ts). The window itself never scrolls: every frame area
// clips, and the panels inside scroll on their own.
import { tick, untrack } from "svelte";
import AgentsPanel from "../agents/AgentsPanel.svelte";
import { reveal } from "../agents/reveal.svelte";
import Approvals from "../approvals/Approvals.svelte";
import { approvalPlace } from "../approvals/place.svelte";
import { approvalQueue } from "../approvals/queue.svelte";
import AuditLog from "../audit/AuditLog.svelte";
import BrowserPane from "../browser/BrowserPane.svelte";
import { sessionBrowsers } from "../browser/browser.svelte";
import Catalog from "../catalog/Catalog.svelte";
import FileStatus from "../editor/FileStatus.svelte";
import { persistOpenFiles } from "../editor/open-files.svelte";
import ProblemCounts from "../editor/ProblemCounts.svelte";
import ProblemsDock from "../editor/ProblemsDock.svelte";
import { VIEW_KEYS } from "../focus/keys";
import { focusMode } from "../focus/mode.svelte";
import Git from "../git/Git.svelte";
import GitDiff from "../git/GitDiff.svelte";
import History from "../history/History.svelte";
import Inbox from "../inbox/Inbox.svelte";
import { reviewInbox } from "../inbox/reviews.svelte";
import { listCommands, registerCommand } from "../keys/commands";
import { registerContextKeys } from "../keys/context-keys";
import Keybindings from "../keys/Keybindings.svelte";
import type { CoreInfo, HistoryEntry } from "../lib/protocol";
import type { ConnectionStatus, Transport } from "../lib/transport";
import LanguageServers from "../lsp/LanguageServers.svelte";
import { registerMachineCommands } from "../machines/commands";
import LinkBanner from "../machines/LinkBanner.svelte";
import ContextMenu from "../menu/ContextMenu.svelte";
import Notifications from "../notify/Notifications.svelte";
import Palette from "../palette/Palette.svelte";
import PairingPrompt from "../remote/PairingPrompt.svelte";
import Search from "../search/Search.svelte";
import { serversDock } from "../servers/dock.svelte";
import ServersDock from "../servers/ServersDock.svelte";
import AgentsPane from "../settings/AgentsPane.svelte";
import { registerSettingsCommands } from "../settings/commands";
import Settings from "../settings/Settings.svelte";
import { settingsWindow } from "../settings/window.svelte";
import Terminals from "../terminal/Terminals.svelte";
import Tree from "../tree/Tree.svelte";
import { provideOvra } from "./context";
import EditorGroup from "./EditorGroup.svelte";
import Icon from "./Icon.svelte";
import { rememberedProject, rememberProject, restoreProject } from "./last-project";
import { Layout, MIN_DOCK, MIN_WIDTH, type Panel } from "./layout.svelte";
import { mainView, VIEW_TITLES } from "./main-view.svelte";
import Rail from "./Rail.svelte";
import Splitter from "./Splitter.svelte";
import TitleBar from "./TitleBar.svelte";
import { registerShellSwitch } from "./which";
import { type SidebarView, Workspace } from "./workspace.svelte";

let { transport }: { transport: Transport } = $props();

const workspace = new Workspace();
// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
const layout = new Layout();
// svelte-ignore state_referenced_locally
const approvals = approvalQueue(transport);
// svelte-ignore state_referenced_locally
const reviews = reviewInbox(transport);

const VIEWS: Record<SidebarView, { name: string }> = {
  files: { name: "Files" },
  search: { name: "Search" },
  git: { name: "Git" },
};

let info = $state<CoreInfo | null>(null);
let error = $state<string | null>(null);
let connection = $state<ConnectionStatus>("connecting");
let wasOpen = $state(false);
let everClosed = $state(false);
let request = 0;
/** The git diff the main area shows instead of the open file, if it is of this project. */
const gitDiff = $derived(workspace.gitDiff?.project === workspace.project?.id ? workspace.gitDiff : null);

$effect(() => persistOpenFiles(transport, workspace));

/** Tasks (docs/specs/tasks-window.md) shows once a project is open; the IDE stays mounted under it. */
const focusing = $derived(focusMode.on && !!workspace.project);
/**
 * Something shows over the task in Tasks, in the main area's place: Reviews,
 * History, the Audit log or Skills and instructions, or a file, a diff or
 * the agent browser opened from a task. The window stays in Tasks; only
 * Open in Code or the switch goes to Code.
 */
const layered = $derived(focusing && (!!mainView.current || focusMode.peek !== null));
/** The open file when a diff showed over the task: the diff closing back to it is the way back to the task. */
let fileUnderDiff: string | null = null;
// A file or diff opened from what shows over the task (Skills and instructions, a diff's Open file) shows there too.
$effect(() => {
  const diff = gitDiff;
  const path = workspace.openPath;
  untrack(() => {
    if (!layered) return;
    if (diff) {
      if (focusMode.peek !== "diff") fileUnderDiff = path;
      focusMode.peek = "diff";
    } else if (focusMode.peek === "diff") focusMode.peek = path !== null && path !== fileUnderDiff ? "file" : null;
    else if (path !== null && mainView.current) focusMode.peek = "file";
  });
});
// svelte-ignore state_referenced_locally
const browsers = sessionBrowsers(transport);
// Try it and the like show the agent browser: over the task in Tasks, until it hides.
$effect(() => {
  const shown = browsers.shown;
  untrack(() => {
    if (shown && focusing) focusMode.peek = "browser";
    else if (!shown && focusMode.peek === "browser") focusMode.peek = null;
  });
});

// Opening a file or a diff shows it: a view in the main area, or Settings, makes way.
$effect(() => {
  void [workspace.openPath, workspace.gitDiff];
  untrack(() => {
    mainView.close(false);
    settingsWindow.close(false);
  });
});

// The window opens the project it had before a reload; until that is
// decided, nothing is forgotten, and the start screen waits so that it does
// not flash up before the project.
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

/** Said politely once a project opens: "Opened demo-app". */
let opened = $state("");
/** The project the window last showed, so only a change is said. */
let lastShown: string | null = null;
// A project that opens takes the place of what had focus (a start screen
// row, a dialog) and the hidden files under Tasks cannot hold it: in Tasks,
// focus goes to the task box, the one thing to do there.
$effect(() => {
  const project = workspace.project;
  if ((project?.id ?? null) === lastShown) return;
  lastShown = project?.id ?? null;
  opened = project ? `Opened ${project.name}` : "";
  if (!project) return;
  void tick().then(() => {
    if (focusMode.on && workspace.project?.id === project.id) document.getElementById("agent-prompt")?.focus();
  });
});

/** Asks the core who it is; only the latest request may update the status. */
function requestInfo() {
  const mine = ++request;
  transport
    .call({ method: "info.get" })
    .then((response) => {
      if (mine !== request) return;
      info = response.data;
      error = null;
    })
    .catch((err: unknown) => {
      if (mine !== request) return;
      error = err instanceof Error ? err.message : String(err);
    });
}

$effect(() =>
  untrack(() => {
    if (!transport.onStatus) {
      connection = "open";
      requestInfo();
      return;
    }
    return transport.onStatus((status) => {
      connection = status;
      if (status !== "open") {
        info = null;
        if (status === "closed") everClosed = true;
        return;
      }
      wasOpen = true;
      requestInfo();
    });
  }),
);

const status = $derived.by((): { text: string; ok: boolean } => {
  if (connection === "open") {
    if (info) return { text: "Connected", ok: true };
    if (error) return { text: `Core unavailable: ${error}`, ok: false };
    return { text: "Connecting…", ok: true };
  }
  if (connection === "refused") return { text: "Core unavailable: it no longer accepts this address", ok: false };
  if (wasOpen) return { text: "Connection to core lost, reconnecting…", ok: false };
  if (everClosed || error) return { text: `Core unavailable: ${error ?? "could not connect, retrying…"}`, ok: false };
  return { text: "Connecting…", ok: true };
});

$effect(() => {
  const offSettings = registerSettingsCommands();
  const offMachines = registerMachineCommands();
  const offSwitch = registerShellSwitch("classic");
  const off = [
    registerCommand({
      id: "view.switch",
      title: "Switch Tasks and Code",
      category: "View",
      keywords: ["focus", "agents only", "ide", "editor", "files"],
      keys: VIEW_KEYS,
      run: async () => {
        focusMode.toggle();
        // The switch to Tasks shows the tasks: Reviews, History and the like that
        // Code showed close, rather than coming over the task.
        if (focusMode.on) mainView.close(false);
        if (!workspace.project) return;
        // What had focus may be hidden now: put it where the person can go on.
        await tick();
        const to = focusMode.on
          ? document.querySelector<HTMLElement>("[data-testid=view-switch] [aria-pressed=true]")
          : document.getElementById("ovra-tabpanel");
        to?.focus();
      },
    }),
    registerCommand({ id: "layout.swap", title: "Swap side panels", category: "View", run: () => layout.swap() }),
    registerCommand({ id: "layout.reset", title: "Reset layout", category: "View", run: () => layout.resetAll() }),
    registerCommand({
      id: "layout.toggle_side",
      title: "Show or hide the sidebar",
      category: "View",
      keywords: ["collapse", "panel"],
      keys: "Mod+0",
      run: () => toggle("side"),
    }),
    registerCommand({
      id: "layout.toggle_agents",
      title: "Show or hide Agents",
      category: "View",
      keywords: ["collapse", "panel"],
      keys: "Alt+Mod+0",
      run: () => toggle("agents"),
    }),
    registerCommand({
      id: "audit.toggle",
      title: "Audit log",
      category: "View",
      keywords: ["history"],
      // The menu bar's key (docs/design/patterns.md).
      keys: "Alt+Mod+L",
      run: () => mainView.toggle("audit"),
    }),
    registerCommand({
      id: "catalog.toggle",
      title: "Skills and instructions",
      category: "View",
      keywords: ["skills", "subagents", "slash commands", "hooks", "mcp", "tools", "rules", "claude.md", "agents.md"],
      run: () => mainView.toggle("catalog"),
    }),
    registerCommand({
      id: "agents.history",
      title: "Agent history",
      category: "Agents",
      keywords: ["past tasks", "sessions", "search", "resume", "continue"],
      run: () => {
        mainView.toggle("history");
      },
    }),
    // The keys of its main-area views; each panel declares its own.
    registerContextKeys([
      { keys: "Escape", title: "Close Settings, Reviews, the Audit log or Skills and instructions", where: "Views" },
    ]),
  ];
  return () => {
    for (const unregister of off) unregister();
    offSettings();
    offMachines();
    offSwitch();
  };
});

const view = $derived(VIEWS[workspace.sidebar]);
/** What had focus when something came over the task: it gets it back with the task. */
let beforeLayer: HTMLElement | null = null;
$effect(() => {
  if (!layered) return;
  untrack(() => {
    const active = document.activeElement;
    beforeLayer = active instanceof HTMLElement && active !== document.body ? active : null;
    // A main view and the browser take focus themselves; a file or diff gets it here, as what it had is hidden now.
    if (focusMode.peek === "file" || focusMode.peek === "diff")
      void tick().then(() => document.getElementById("ovra-tabpanel")?.focus());
  });
  return registerCommand({ id: "view.back", title: "Back to the task", category: "View", run: back });
});

/** Closes what shows over the task; the task, as it was, comes back with the focus it had. */
async function back(): Promise<void> {
  const peek = focusMode.peek;
  focusMode.peek = null;
  if (peek === "browser") browsers.shown = false;
  if (peek === "diff") workspace.gitDiff = null;
  mainView.close(false);
  const to = beforeLayer;
  beforeLayer = null;
  await tick();
  if (to?.isConnected && to.checkVisibility?.() !== false) to.focus();
  else document.querySelector<HTMLElement>("[data-testid=agents] h2")?.focus();
}

/** What shows over the task goes on in Code, with the IDE around it. */
function layerToCode(): void {
  beforeLayer = null;
  void listCommands()
    .find((c) => c.id === "view.switch")
    ?.run();
}
/** Hidden panels. Code shows code: Agents is hidden there until the person shows it. */
const folded = $derived({
  side: !!workspace.project && layout.side.collapsed,
  agents: layout.agents.collapsed,
});
/**
 * Code without its Agents column, or Tasks while something shows over the
 * task: a request that waits floats over the corner instead.
 */
const noAgents = $derived((folded.agents && !focusing) || layered);
let floatBox = $state<HTMLElement | null>(null);
$effect(() => {
  approvalPlace.float = noAgents ? floatBox : null;
});

/** The start screen has no Agents column, unless a request of an earlier project waits there. */
const solo = $derived(!workspace.project && approvals.pending.length === 0);

/**
 * The grid's tracks and areas; narrow windows replace them in the stylesheet.
 * The rail sits on the edge of its panel's side, and a folded rail's panel
 * leaves no strip: the rail's buttons show it again; a hidden Agents
 * column leaves none either.
 */
const grid = $derived.by(() => {
  const left = layout.left;
  const right: Panel = left === "side" ? "agents" : "side";
  const track = (panel: Panel) => (folded[panel] ? "0" : `minmax(0, ${layout.width(panel)}px)`);
  const handle = (panel: Panel) => (folded[panel] ? "0" : "8px");
  const main = "minmax(320px, 1fr)";
  let tracks = `${track(left)} ${handle(left)} ${main} ${handle(right)} ${track(right)}`;
  let row = `${left} ${left}-handle main ${right}-handle ${right}`;
  if (!workspace.project) {
    // The start screen: the start page takes the main area's place, and there is no rail.
    tracks = solo
      ? `0 0 ${main} 0 0`
      : left === "side"
        ? `0 0 ${main} ${handle(right)} ${track(right)}`
        : `${track(left)} ${handle(left)} ${main} 0 0`;
    row = solo
      ? "side side side side side"
      : left === "side"
        ? "side side side agents-handle agents"
        : "agents agents-handle side side side";
    return `--tracks: 0 ${tracks}; --shell-row: "rail ${row}";`;
  }
  return layout.left === "side"
    ? `--tracks: var(--rail-w) ${tracks}; --shell-row: "rail ${row}";`
    : `--tracks: ${tracks} var(--rail-w); --shell-row: "${row} rail";`;
});

const PANELS: Panel[] = ["side", "agents"];

/** The handle between the editor groups. */
const GROUP_HANDLE = 8;
/** How wide the two editor groups are together, for their splitter. */
let groupsWidth = $state(0);
let groupsBox = $state<HTMLElement>();
$effect(() => {
  const box = groupsBox;
  if (!box || typeof ResizeObserver === "undefined") return;
  const observer = new ResizeObserver(() => {
    groupsWidth = box.clientWidth;
  });
  observer.observe(box);
  return () => observer.disconnect();
});
const groupsRoom = $derived(Math.max(0, groupsWidth - GROUP_HANDLE));
/** The tracks of the tab row and the files while the main area is split; both use them, so tabs sit above their file. */
const groupColumns = $derived(`minmax(0, ${layout.groups}fr) ${GROUP_HANDLE}px minmax(0, ${1 - layout.groups}fr)`);

/**
 * The main area's height bounds the bottom dock's; the dock's own is where its
 * handle starts. Null while not measured (or hidden), so the dock is not
 * clamped to its minimum before the first measurement.
 */
let mainHeight = $state<number | null>(null);
let dockHeight = $state(0);
let mainBox = $state<HTMLElement>();
let dockBox = $state<HTMLElement>();
$effect(() => {
  const main = mainBox;
  const dock = dockBox;
  if (!main || !dock) return;
  const measure = () => {
    mainHeight = main.clientHeight || null;
    dockHeight = dock.clientHeight;
  };
  measure();
  if (typeof ResizeObserver === "undefined") return;
  const observer = new ResizeObserver(measure);
  observer.observe(main);
  observer.observe(dock);
  return () => observer.disconnect();
});
const dockMax = $derived(layout.dockMax(mainHeight ?? 0));
const dockSize = $derived(layout.dockHeight(mainHeight));
const dockBasis = $derived(dockSize === null ? undefined : `${dockSize}px`);

function resizeGroups(width: number): void {
  if (groupsRoom <= 0) return;
  layout.resizeGroups(Math.min(Math.max(width, MIN_WIDTH), groupsRoom - MIN_WIDTH) / groupsRoom);
}

function edge(panel: Panel): "left" | "right" {
  return layout.left === panel ? "left" : "right";
}

/**
 * Hides or shows `panel`. Focus inside a panel that hides goes to what
 * shows it again (the rail's button for the rail's panel), or to the files.
 */
/** History's row: its session in the Agents panel, in its own project, which opens first. */
async function openFromHistory(entry: HistoryEntry): Promise<void> {
  const { session } = entry;
  if (workspace.project?.id !== session.project) {
    try {
      const opened = (await transport.call({ method: "projects.open", params: { id: session.project } })).data;
      workspace.openPath = null;
      workspace.mode = "view";
      workspace.project = opened;
    } catch {
      return;
    }
  }
  reveal.session = session.id;
  mainView.close(false);
  // Code without its Agents column shows a task in Tasks.
  if (folded.agents) focusMode.set(true);
}

async function toggle(panel: Panel): Promise<void> {
  const fold = !folded[panel];
  const area = document.querySelector(panel === "side" ? "[data-testid=sidebar]" : "[data-testid=agents]");
  const inside = !!area?.contains(document.activeElement);
  layout.setCollapsed(panel, fold);
  if (!fold || !inside) return;
  await tick();
  const back =
    panel === "side"
      ? document.querySelector<HTMLElement>(`nav[aria-label="Views"] [aria-label="${view.name}"]`)
      : document.getElementById("ovra-tabpanel");
  back?.focus();
}

/** A press on a file's tab while a view covers the files: back to that file, even the one already open. */
function backToFiles(event: MouseEvent): void {
  if (mainView.current && event.target instanceof Element && event.target.closest("[role=tab]")) mainView.close(false);
}

/** Bumped to ask again whether Claude is ready: the person may have fixed it in a terminal meanwhile. */
let claudeCheck = $state(0);

/** The window is back: on the start screen, Claude's check runs again. */
function recheckClaude(): void {
  if (!workspace.project) claudeCheck++;
}

/** The oldest waiting request's task, in Tasks; the pointer chose it, so nothing takes focus or dims. */
async function openInTasks(): Promise<void> {
  const oldest = approvals.pending[0];
  if (oldest) reveal.session = oldest.session;
  if (layered) return back();
  await listCommands()
    .find((c) => c.id === "view.switch")
    ?.run();
}

/** Moves to the first waiting request: in the Agents column, or over the code while Code hides it. */
async function showApprovals(): Promise<void> {
  void listCommands()
    .find((c) => c.id === "approvals.focus")
    ?.run();
}
</script>

<svelte:window bind:innerWidth={layout.viewport} onfocus={recheckClaude} />
<Keybindings />
<div
  class="shell"
  class:start={!workspace.project}
  class:viewing={!workspace.project && !!mainView.current}
  class:solo
  class:rail-right={layout.swapped}
  class:focus={focusing}
  class:layered
  class:peek-browser={layered && focusMode.peek === "browser"}
  class:no-agents={noAgents}
  style={grid}>
  {#if transport.remote}<LinkBanner remote={transport.remote} />{/if}
  <div class="title-area">
    <TitleBar
      {layout}
      shown={{ side: !folded.side }}
      approvals={approvals.pending.length}
      {toggle}
      {showApprovals}
      inbox={reviews}
    />
  </div>
  <div class="rail-area"><Rail {layout} /></div>
  <!-- On the start screen the project list is the page's main content: the
       sidebar is its main landmark then, and a complementary one beside the
       files once a project is open (or while a view such as Settings is the
       main area). -->
  <div
    class="panel side"
    role={!workspace.project && !mainView.current ? "main" : "complementary"}
    data-testid="sidebar"
    aria-label={workspace.project ? view.name : "Projects"}>
    <div class="body" hidden={folded.side}>
      <!-- The file tree draws its own header; Search and Git get one here. -->
      {#if workspace.project && workspace.sidebar !== "files"}
        <div class="head"><span class="name">{view.name}</span></div>
      {/if}
      <div class="sidebar-view" data-scroll-fallback hidden={!!workspace.project && workspace.sidebar !== "files"}>
        {#if workspace.project || !restoring}<Tree />{/if}
      </div>
      <div class="sidebar-view" data-scroll-fallback hidden={!workspace.project || workspace.sidebar !== "search"}><Search /></div>
      <div class="sidebar-view" data-scroll-fallback hidden={!workspace.project || workspace.sidebar !== "git"}><Git /></div>
      {#if !workspace.project && !restoring}
        <!-- The start screen's second column: whether the agents are ready, before any project is open. -->
        <section class="claude-column" aria-labelledby="start-claude">
          <h2 id="start-claude">Agents</h2>
          <div class="claude-scroll">{#key claudeCheck}<AgentsPane />{/key}</div>
        </section>
      {/if}
    </div>
  </div>
  {#each PANELS as panel (panel)}
    {#if !folded[panel] && (panel === "agents" || workspace.project)}
      <div class="handle {panel}-handle">
        <Splitter
          label={panel === "side" ? `Resize ${view.name}` : "Resize Agents"}
          width={layout.width(panel)}
          max={layout.max(panel)}
          edge={edge(panel)}
          onresize={(width) => layout.resize(panel, width)}
          onreset={() => layout.reset(panel)}
        />
      </div>
    {/if}
  {/each}
  <main data-testid="main" hidden={!workspace.project && !mainView.current} bind:this={mainBox}>
    {#if layered}
      <!-- Over the task in Tasks: the way back to it, and the one way on to Code. -->
      <div class="layer-bar" data-testid="layer-bar">
        <button type="button" class="btn quiet sm" onclick={back}
          ><Icon name="chevron-left" small />{approvalPlace.task ? "Back to task" : "Back to Tasks"}</button
        >
        <!-- What shows names itself: a view in its heading, a file or diff in its own bar. -->
        <span class="spacer"></span>
        <button type="button" class="btn quiet sm" onclick={layerToCode}>Open in Code</button>
      </div>
    {/if}
    <!-- The open files' tabs stay in sight under a view (Settings, Audit log,
         Reviews), which shows as one more tab: a file's tab brings it back. -->
    <div
      class="tab-row"
      class:covered={!!mainView.current}
      class:split={!!workspace.other}
      style:--groups={groupColumns}
    >
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="tab-strip" onclickcapture={backToFiles}><EditorGroup group={0} part="tabs" /></div>
      {#if workspace.other}
        <span aria-hidden="true"></span>
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="tab-strip" onclickcapture={backToFiles}><EditorGroup group={1} part="tabs" /></div>
      {/if}
      {#if mainView.current}
        {@const title = VIEW_TITLES[mainView.current]}
        <div class="view-tab" data-testid="view-tab">
          <span class="view-name">{title}</span>
          <button
            type="button"
            class="view-close"
            aria-label={`Close ${title}`}
            title="Close (Escape)"
            aria-keyshortcuts="Escape"
            onclick={() => mainView.close()}><Icon name="close" small /></button
          >
        </div>
      {/if}
    </div>
    <!-- A view takes the files' place; they stay mounted under it. -->
    <div class="files" hidden={!!mainView.current}>
    <!-- The selected tab: a git diff (a tab of its own) or the open file, which stays mounted under the diff. -->
    <div
      class="view"
      id="ovra-tabpanel"
      role="tabpanel"
      tabindex="-1"
      aria-label={gitDiff ? `Diff of ${gitDiff.path}` : (workspace.openPath ?? "No file open")}
    >
      <!-- An each block keeps the closing diff's target: an if block would hand it null while it unmounts. -->
      {#each gitDiff ? [gitDiff] : [] as target (target)}
        <GitDiff {target} />
      {/each}
      <!-- One or two editor groups side by side, with a handle between them. -->
      <div
        class="file"
        class:split={!!workspace.other}
        hidden={!!gitDiff}
        style:--groups={groupColumns}
        bind:this={groupsBox}
      >
        <EditorGroup group={0} part="file" />
        {#if workspace.other}
          <div class="handle group-handle">
            <Splitter
              label="Resize editor groups"
              width={Math.round(layout.groups * groupsRoom)}
              max={Math.max(MIN_WIDTH, groupsRoom - MIN_WIDTH)}
              edge="left"
              onresize={resizeGroups}
              onreset={() => layout.resizeGroups(0.5)}
            />
          </div>
          <EditorGroup group={1} part="file" />
        {/if}
      </div>
    </div>
    </div>
    {#if mainView.current === "audit"}<AuditLog
      />{:else if mainView.current === "catalog"}<Catalog />{:else if mainView.current === "history"}<History
        onopen={openFromHistory}
      />{/if}
    <!-- Reviews stays mounted while closed: it keeps the choice and drafts, and agents' asks. -->
    <Inbox inbox={reviews} />
    <BrowserPane />
    <!-- The bottom dock: terminals and, next to them, the dev servers that run and the problems. -->
    <div class="dock" style:flex-basis={dockBasis} bind:this={dockBox}>
      <div class="dock-handle">
        <Splitter
          label="Resize the bottom panel"
          width={dockSize ?? dockHeight}
          min={MIN_DOCK}
          max={dockMax}
          edge="bottom"
          onresize={(height) => layout.resizeDock(height, mainHeight ?? 0)}
          onreset={() => layout.resizeDock(null, mainHeight ?? 0)}
        />
      </div>
      <Terminals />
      <ServersDock />
      <ProblemsDock />
    </div>
  </main>
  <!-- In Tasks the agents' work is all the page shows: its main landmark. -->
  <div
    class="panel agents"
    role={focusing ? "main" : "complementary"}
    data-testid="agents"
    data-hidden={folded.agents && !focusing ? "" : undefined}
    data-covered={layered ? "" : undefined}
    aria-label={focusing ? "Tasks" : "Agents and approvals"}>
    <!-- One column, top to bottom: approvals (bounded, they scroll themselves),
         then Agents, whose list or transcript scrolls above a reply box that
         stays in sight. Agents draws its own header; folding and swapping
         are the title bar's and the palette's. -->
    <div class="body column" hidden={noAgents}>
      <Approvals />
      <div class="agents-panel"><AgentsPanel /></div>
    </div>
  </div>
  {#if noAgents}
    <!-- Code without its Agents column: the approvals come here, over the code's corner, while one waits. -->
    <div class="request-float" data-testid="request-float" bind:this={floatBox} hidden={approvals.pending.length === 0}>
      <button type="button" class="btn quiet sm open-task" onclick={openInTasks}
        >{layered ? "Go to its task" : "Open in Tasks"}</button
      >
    </div>
  {/if}
  <!-- Only what needs a person: the connection when it is lost (screen
       readers still hear it come and go), and on the right the open file's
       quiet facts and what runs for the open project. -->
  <footer>
    <span
      class="status"
      data-testid="status"
      role="status"
      class:error={!status.ok}
      class:quiet={status.ok}
      title={info ? `${info.name} ${info.version} (${info.mode})` : undefined}>{status.text}</span
    >
    <span class="visually-hidden" aria-live="polite" data-testid="project-opened">{opened}</span>
    <span class="footer-end">
      <!-- Focus shows no code: no problems, file facts or language servers. -->
      {#if !focusing}<ProblemCounts />{/if}
      <!-- Quiet facts about the open file, while it is what the main area shows. -->
      {#if !gitDiff && !mainView.current && !focusing}<FileStatus />{/if}
      {#if serversDock.running > 0 && !serversDock.shown && !focusing}
        <button type="button" class="running" onclick={() => (serversDock.shown = true)}
          >{serversDock.running === 1 ? "1 server running" : `${serversDock.running} servers running`}</button
        >
      {/if}
      {#if !focusing}<LanguageServers />{/if}
      <PairingPrompt />
    </span>
  </footer>
  <!-- Settings: a window over the app; the palette and menus still open over it. -->
  {#if settingsWindow.open}<Settings />{/if}
  <Notifications />
  <ContextMenu />
  {#if connection === "refused"}
    <section class="refused" role="alert" aria-labelledby="refused-title">
      <h2 id="refused-title">Ovra was restarted</h2>
      <p>This page uses the address of an earlier run, and the new run does not accept it.</p>
      <p>
        Open the new address instead. Ovra prints it when it starts, on a line that begins with
        <code>OVRA_URL=</code> (for example in the terminal running <code>just dev-headless</code>).
      </p>
    </section>
  {/if}
  {#if workspace.paletteOpen}
    <Palette />
  {/if}
</div>

<style>
  .shell {
    /* The title bar's height. The desktop app's overlay title bar on macOS is
       taller: the traffic lights sit 26 px from the window's top (see
       TitleBar), so the bar's middle lines up with theirs. */
    --title-h: 36px;
    position: relative;
    display: grid;
    height: 100%;
    /* Nothing in the frame scrolls, not even through scrollIntoView: only the panels' own lists do. */
    overflow: clip;
    background: var(--s0);
    /* The panels and the main area are islands on the window's own tone:
       rounded, 8 px apart, with nothing drawn between them. */
    padding-inline: var(--sp-2);
    grid-template-columns: var(--tracks);
    grid-template-rows: var(--title-h) minmax(0, 1fr) 28px;
    grid-template-areas:
      "title title title title title title"
      var(--shell-row)
      "footer footer footer footer footer footer";
  }
  :global([data-chrome="overlay"]) .shell {
    --title-h: 52px;
  }
  /* A hairline under the title bar and above the status bar, like the ones
     the splitters draw between the panels: a border, which forced colours
     keep, unlike a shadow. */
  .title-area {
    grid-area: title;
    z-index: 2;
    box-sizing: border-box;
    min-width: 0;
    /* Sideways only: the title bar's tooltips hang below it. */
    overflow-x: clip;
  }
  .rail-area {
    grid-area: rail;
    display: flex;
    flex-direction: column;
  }
  .rail-area > :global(nav) {
    flex: 1;
  }
  .panel {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: clip;
    background: var(--s1);
  }
  .panel,
  main {
    margin-bottom: var(--sp-2);
    border-radius: var(--r-lg);
    box-shadow: 0 0 0 1px var(--separator);
  }
  .side {
    grid-area: side;
  }
  .agents {
    grid-area: agents;
  }
  /* The start page in the main area's tone, Claude in the side panels'. */
  .start .side {
    background: var(--s2);
  }
  .start .side > .body {
    flex-direction: row;
  }
  /* Its title stays; Claude's facts scroll under it in a short window. */
  .claude-column {
    display: flex;
    flex: none;
    flex-direction: column;
    width: 340px;
    padding: var(--sp-16) var(--sp-6) 0;
    background: var(--s1);
  }
  .claude-scroll {
    flex: 1;
    min-height: 0;
    padding-bottom: var(--sp-6);
    overflow-y: auto;
  }
  .claude-column h2 {
    flex: none;
    margin: 0 0 var(--sp-3);
    font-size: var(--fs-ui);
    font-weight: 500;
    color: var(--text-2);
  }
  .start .rail-area,
  .solo .agents,
  .solo .agents-handle {
    display: none;
  }

  .body {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }
  .body[hidden],
  .files[hidden],
  .sidebar-view[hidden],
  main[hidden],
  .file[hidden] {
    display: none;
  }
  /* Every side panel's header: the file tree's and the Agents panel's have the same height and inset. */
  .head {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--gap-ctl);
    box-sizing: border-box;
    height: 44px;
    padding: 0 var(--sp-2) 0 var(--pad-panel);
    font-weight: 600;
  }
  /* Nothing in the column may be taller than the column. */
  .column {
    overflow: clip;
  }
  /* With nothing to approve, the approvals band takes no room. Focus in it
     (the shortcut, the last answer) opens it in the column's flow, above the
     Agents header instead of over it. It closes a moment after focus leaves,
     so the click that moved focus still lands where it was aimed. */
  .column > :global(section.approvals.idle) {
    max-height: 0;
    overflow: hidden;
    transition: max-height 0s 0.4s;
  }
  .column > :global(section.approvals.idle:focus-within) {
    max-height: 120px;
    transition: none;
  }
  .column > :global(section.approvals.idle > .body) {
    position: static;
    width: auto;
    height: auto;
    padding: var(--sp-3);
    clip-path: none;
    white-space: normal;
    box-shadow: none;
  }
  .agents-panel {
    display: contents;
  }
  .agents-panel[hidden] {
    display: none;
  }

  /* Tasks (docs/specs/tasks-window.md): only the agents' work, across the window; the IDE stays mounted, hidden. */
  .shell.focus {
    height: 100%;
    overflow: clip;
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: var(--title-h) minmax(0, 1fr) 28px;
    grid-template-areas:
      "title"
      "agents"
      "footer";
  }
  .focus .rail-area,
  .focus .side,
  .focus .handle,
  .focus main {
    display: none;
  }
  /* Something over the task: the main area takes the task's place, without the tabs and the terminals around it. */
  .shell.focus.layered main {
    display: flex;
    grid-area: agents;
  }
  .layered .tab-row,
  .layered .dock,
  .peek-browser .files {
    display: none;
  }
  .layer-bar {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--gap-ctl);
    min-width: 0;
    padding: var(--sp-1) var(--sp-3);
    border-bottom: 1px solid var(--separator);
  }
  .layer-bar .spacer {
    flex: 1;
  }
  /* Over the code's corner, above the status bar. When requests pile up only
     their list scrolls: the Approvals title and Hide stay on top. */
  .request-float {
    position: fixed;
    right: 16px;
    bottom: 40px;
    z-index: 20;
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    width: min(400px, calc(100vw - 32px));
    max-height: min(70vh, 560px);
    padding: var(--sp-1);
    overflow: hidden;
    background: var(--s2);
    border-radius: var(--r-lg);
    box-shadow: var(--card-shadow);
  }
  .request-float[hidden] {
    display: none;
  }
  .request-float > :global(.approvals) {
    max-height: none;
  }
  .request-float .open-task {
    order: 1;
    align-self: flex-end;
    /* On the approvals header's Hide: --pad-panel from the card's edge. */
    margin: 0 var(--sp-3) var(--sp-3) 0;
  }
  .no-agents .agents,
  .no-agents .agents-handle {
    display: none;
  }
  .sidebar-view {
    flex: 1;
    min-height: 0;
    /* A view that needs more room than a short window gives scrolls here, not
       the page; each view keeps its own title in place and scrolls the rest
       itself (data-scroll-fallback tells tests/e2e/pinned.ts so). */
    overflow-y: auto;
  }
  .handle {
    min-width: 0;
  }
  .side-handle {
    grid-area: side-handle;
  }
  .agents-handle {
    grid-area: agents-handle;
  }
  main {
    grid-area: main;
    display: flex;
    flex-direction: column;
    min-width: 0;
    overflow: clip;
    background: var(--s2);
  }
  .tab-row {
    display: flex;
    flex: none;
    align-items: flex-end;
    min-width: 0;
    background: var(--s1);
  }
  .tab-strip {
    flex: 0 1 auto;
    min-width: 0;
  }
  /* Under a view, the open file's tab is no longer the selected one: the view's is. */
  .covered :global(.tabs .tab.active) {
    font-weight: 400;
    color: var(--text-2);
    background: none;
  }
  .view-tab {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
    height: var(--ctl-lg);
    margin: var(--sp-1) var(--sp-2) 0;
    padding: 0 2px 0 var(--sp-3);
    font-weight: 500;
    background: var(--s2);
    border-radius: var(--r-md) var(--r-md) 0 0;
    user-select: none;
  }
  /* After the file tabs, the same gap as between them. */
  .tab-strip:has(:global(.tabs)) + .view-tab {
    margin-left: calc(-1 * var(--sp-2));
  }
  .view-close {
    display: grid;
    place-items: center;
    width: var(--ctl-sm);
    height: var(--ctl-sm);
    padding: 0;
    color: var(--text-2);
    background: none;
    border: 0;
    border-radius: var(--r-control);
    cursor: default;
  }
  .view-close:hover {
    color: var(--text);
    background: var(--s3);
  }
  .files {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }
  .view {
    flex: 1;
    min-height: 0;
  }
  /* The start screen with a view open (Settings, say): the view takes the start page's place. */
  .viewing > .side {
    display: none;
  }
  .viewing > main {
    grid-area: side;
  }
  .file {
    height: 100%;
  }
  .split {
    display: grid;
    grid-template-columns: var(--groups) auto;
  }
  .file.split {
    grid-template-columns: var(--groups);
  }
  .group-handle {
    background: var(--s2);
  }
  footer {
    grid-area: footer;
    display: flex;
    align-items: center;
    gap: var(--gap-group);
    min-width: 0;
    padding: 0 var(--pad-panel);
    /* No clip: the language server list opens upwards from here. */
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  /* Terminals and servers share the dock side by side; it takes no room while both are hidden.
     The dock is a panel, in the side panels' tone under a hairline, so it never
     reads as more of the file above it. */
  .dock {
    position: relative;
    display: flex;
    flex: 0 0 40%;
    min-height: 120px;
    background: var(--s1);
    border-top: 1px solid var(--separator);
  }
  .dock > :global(section:not([hidden]) ~ section:not([hidden])) {
    border-left: 1px solid var(--separator);
  }
  .dock:not(:has(> section:not([hidden]))) {
    display: none;
  }
  /* Centred on the dock's top hairline, over the file above as much as over the dock. */
  .dock-handle {
    position: absolute;
    top: -5px;
    left: 0;
    right: 0;
    height: 9px;
    z-index: 5;
  }
  .dock > :global(section) {
    flex: 1 1 0;
    min-width: 0;
  }
  .running {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-2);
    padding: 0 var(--sp-2);
    font: inherit;
    color: var(--text-2);
    background: none;
    border: 0;
    border-radius: var(--r-sm);
    cursor: default;
  }
  .running:hover {
    color: var(--text);
    background: var(--s3);
  }
  .running::before {
    content: "";
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--ok);
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .status {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-2);
    white-space: nowrap;
  }
  .footer-end {
    display: flex;
    align-items: center;
    gap: var(--gap-group);
    margin-left: auto;
    min-width: 0;
  }
  .status::before {
    content: "";
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--ok);
  }
  .status.error {
    color: var(--danger);
  }
  .status.quiet {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
  .status.error::before {
    background: var(--danger);
  }
  .refused {
    position: fixed;
    inset: 0;
    z-index: 200;
    display: flex;
    flex-direction: column;
    justify-content: center;
    padding: 0 max(var(--pad-panel), calc(50vw - 280px));
    background: var(--s1);
  }
  .refused h2 {
    margin: 0 0 var(--sp-3);
    font-size: 20px;
    font-weight: 600;
  }
  .refused p {
    margin: 0 0 var(--sp-2);
    color: var(--text-2);
  }
  @media (forced-colors: active) {
    .handle {
      border-inline: 1px solid CanvasText;
    }
  }
  /* About 200% zoom on a laptop: Agents moves under the main area and nothing resizes. */
  @media (max-width: 900px) {
    .shell,
    .shell.start {
      grid-template-columns: var(--rail-w) minmax(0, 220px) minmax(0, 1fr);
      /* Both rows give way in a short window, so nothing falls under the window's edge. */
      grid-template-rows: var(--title-h) minmax(0, 1fr) minmax(0, 50%) 28px;
      grid-template-areas:
        "title title title"
        "rail side main"
        "rail agents agents"
        "footer footer footer";
    }
    .shell.start {
      grid-template-areas:
        "title title title"
        "side side side"
        "agents agents agents"
        "footer footer footer";
    }
    .shell.solo {
      grid-template-rows: 44px minmax(0, 1fr) 28px;
      grid-template-areas:
        "title title title"
        "side side side"
        "footer footer footer";
    }
    /* Code without its Agents column gives the code the row Agents had. */
    .shell.no-agents:not(.start) {
      grid-template-rows: var(--title-h) minmax(0, 1fr) 0 28px;
    }
    .handle {
      display: none;
    }
    .start .side > .body {
      flex-direction: column;
    }
    .claude-column {
      width: auto;
      padding-top: var(--sp-6);
    }

  }
  /* Narrower still: one column, the rail a row; the page scrolls down, never sideways. */
  @media (max-width: 600px) {
    .shell,
    .shell.start {
      height: auto;
      min-height: 100%;
      overflow-x: clip;
      overflow-y: visible;
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: var(--title-h) 44px minmax(320px, 70vh) minmax(200px, 40vh) minmax(200px, 40vh) 28px;
      grid-template-areas:
        "title"
        "rail"
        "main"
        "side"
        "agents"
        "footer";
    }
    .shell.start {
      grid-template-rows: 44px minmax(320px, auto) minmax(200px, 40vh) 28px;
      grid-template-areas:
        "title"
        "side"
        "agents"
        "footer";
    }
    .shell.no-agents:not(.start) {
      grid-template-rows: var(--title-h) 44px minmax(320px, 70vh) minmax(200px, 40vh) 0 28px;
    }
    .shell.solo {
      grid-template-rows: 44px minmax(320px, auto) 28px;
      grid-template-areas:
        "title"
        "side"
        "footer";
    }
    .rail-area > :global(nav) {
      flex-direction: row;
      padding: 0 var(--sp-2);
    }
  }

</style>
