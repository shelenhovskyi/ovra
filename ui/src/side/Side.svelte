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
// whole window (the expand button beside the close button) and nothing under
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
import DidAlone from "../access/DidAlone.svelte";
import { agentPrefs } from "../agents/prefs.svelte";
import { providers } from "../agents/providers.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { isEnded } from "../agents/status";
import AuditLog from "../audit/AuditLog.svelte";
import { codeHost, codeSlot } from "../code/host.svelte";
import TaskCode from "../code/TaskCode.svelte";
import { reviewInbox } from "../inbox/reviews.svelte";
import { registerBoardCommand } from "../keys/board-commands";
import { formatShortcut, isApple } from "../keys/shortcut";
import { focusWhenDrawn } from "../kit/drawn";
import { appear, type Box, reveal } from "../kit/motion";
import { inBackground, WORD, WORD_GLYPH, type Word, word, wordStatus } from "../kit/status";
import type { SessionId } from "../lib/protocol";
import type { SimulatorStatus } from "../lib/protocol/simulator";
import { isMenuKey, type MenuAnchor, openContextMenu } from "../menu/context-menu.svelte";
import { liveNeeds } from "../needs/live.svelte";
import { needsOf } from "../needs/queue";
import { openReview } from "../review/open-review.svelte";
import ReviewTab from "../review/ReviewTab.svelte";
import ServersPanel from "../servers/ServersPanel.svelte";
import { ProjectServers } from "../servers/servers.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import type { Side, SideTab } from "../shell/workspace.svelte";
import { showsTab } from "../simulator/model";
import SimulatorPanel from "../simulator/SimulatorPanel.svelte";
import Preview from "../task/Preview.svelte";
import { shownServer } from "../task/preview-wish.svelte";
import { ownServers } from "../task/tabs";
import AgentTerminalPane from "../terminal/AgentTerminalPane.svelte";
import { agentTerminals } from "../terminal/agent-terminals.svelte";
import AgentCommands from "./AgentCommands.svelte";
import { keepChangesWidth } from "./changes-width";
import Data from "./Data.svelte";
import { hiddenTabs } from "./hidden-tabs.svelte";
import Logs from "./Logs.svelte";
import Monitor from "./Monitor.svelte";
import {
  changeCount,
  changedSessions,
  firstPart,
  foldParts,
  loadSide,
  saveSide,
  shownTabs,
  showsTerminal,
  sideTabs,
  tabChoices,
} from "./model";
import PartChat from "./PartChat.svelte";
import PartPicker from "./PartPicker.svelte";
import { sidePick } from "./pick.svelte";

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
      const box = (over ?? slot)?.querySelector('[role="tablist"][aria-label="Side"]')?.getBoundingClientRect();
      if (box) chooseTabs({ x: box.left, y: box.bottom + 4, returnFocus: tabButtons[tab] ?? null });
    });
  }),
);

/** The strip's own menu (right-click, Shift+F10 or "Choose side tabs"): which tabs it shows. */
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
const expandKeys = formatShortcut("Mod+Shift+Enter", isApple());

const side = $derived(workspace.side);
const selected = $derived(workspace.selected);
const info = $derived(selected === "coordinator" ? null : (sessions.byId.get(selected) ?? null));
const project = $derived(info?.project ?? workspace.project?.id ?? null);
/** The simulators on this computer, asked when the side opens and for each project (docs/specs/simulator.md). */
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
  if (!side.open) return;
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
  if (!side.open) return;
  untrack(() => void findLogs(of, task));
});
// A server that starts, or a run an agent leaves, may be the first source.
$effect(() =>
  transport.onEvent((event) => {
    if (logs || !workspace.side.open) return;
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
  if (!side.open) return;
  untrack(() => void findData(of, task));
});
/** The task's parts, for its Parts tab: each one's conversation beside the task (docs/specs/several-projects.md, S3). */
const parts = $derived(info ? sessions.workers(info.id) : []);
/** The tabs this place has; the strip shows those the person did not hide (`hiddenTabs`) and the open one. */
const available = $derived(
  sideTabs(selected, showsTab(simulator), parts.length > 0, agentPrefs.showResources, logs, data),
);
const tabs = $derived(
  shownTabs(available, hiddenTabs.ids, available.some((t) => t.id === side.tab) ? side.tab : "changes"),
);
const tab = $derived<SideTab>(tabs.some((t) => t.id === side.tab) ? side.tab : (tabs[0]?.id ?? "changes"));
/** The part the Parts tab shows: the one picked, else the first that waits for the person, else one at work. */
const talking = $derived.by(() => {
  const picked = sidePick.part;
  if (picked && parts.includes(picked)) return picked;
  return firstPart(parts, partWord, (p) => needsOf(needs.list, p) !== null);
});
/** In the Parts menu the finished parts come last; the one shown stays where it is. */
const folded = $derived(foldParts(parts, partWord, talking));
const talkingInfo = $derived(talking ? (sessions.byId.get(talking) ?? null) : null);
/** A part waits for the person: the Parts tab carries a warm dot. */
const partWaits = $derived(parts.some((p) => needsOf(needs.list, p) !== null));
const scope = $derived(info ? side.scope : "project");
/** The task and its parts; a split task's changes are its parts'. */
const task = $derived(info ? [info.id, ...sessions.workers(info.id)] : []);
const count = $derived(changeCount(task, inbox.items));
const changed = $derived(changedSessions(task, inbox.items));
/** Whose changes show: the part the person (or the task's Show changes) picked, else the first that has any. */
const picked = $derived(sidePick.part);
const shown = $derived(picked && changed.includes(picked) ? picked : (changed[0] ?? info?.id ?? null));
const label = $derived(info ? "What this task touches" : "Your project");
/** Whose commands the Terminal tab lists: the part picked on Parts or Changes, else the whole task's. */
const commandsOf = $derived(picked && task.includes(picked) ? [picked] : task);
/** Terminals the task's agents type into (`term_open`), shown before their commands unless the person asked for those. */
const terminalsOf = $derived(agentTerminals(transport).of(commandsOf));
let commandsWanted = $state(false);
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
    const patch = shownServer(event, workspace.project?.id ?? null, workspace.selected, workspace.side);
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
    else if (terminal && !codeHost.terminalOpen) void codeHost.showTerminal?.();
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
  return `${sessions.name(id)}${idNote}`;
}

function set(patch: Partial<Side>): void {
  workspace.setSide(patch);
}

/** Expand or collapse (the button or Mod+Shift+Enter); a closed side opens Full. A task's changes keep the pick. */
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

/** A tab picked on the Coordinator page shows the project, also once a task is opened (its terminal stays). */
function pick(tab: SideTab): Partial<Side> {
  return info ? { tab } : { tab, scope: "project" };
}

const tabButtons: Partial<Record<SideTab, HTMLButtonElement>> = {};

/** Left and Right (Home, End) move along the tabs and show each, as a tab list does. */
function tabKey(event: KeyboardEvent, index: number): void {
  const last = tabs.length - 1;
  const steps: Record<string, number> = {
    ArrowRight: index === last ? 0 : index + 1,
    ArrowLeft: index === 0 ? last : index - 1,
    Home: 0,
    End: last,
  };
  const to = steps[event.code];
  const next = to === undefined ? undefined : tabs[to]?.id;
  if (!next) return;
  event.preventDefault();
  set(pick(next));
  tabButtons[next]?.focus();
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
    place = {
      top: r.top,
      right: window.innerWidth - r.right,
      bottom: window.innerHeight - r.bottom,
      left: cover ? r.left : 0,
    };
  };
  measure();
  window.addEventListener("resize", measure);
  return () => window.removeEventListener("resize", measure);
});

const ids = $derived(`side-${selected}`);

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

let was = untrack(() => ({ selected, open: side.open, width: side.width, tab }));
$effect.pre(() => {
  const now = { selected, open: side.open, width: side.width, tab };
  const before = was;
  was = now;
  if (now.selected !== before.selected) return;
  const focus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  const inside = !!focus && (!!slot?.contains(focus) || !!over?.contains(focus));
  // The open side turned to another tab from outside it (Show changes beside Parts): the focus goes with it.
  if (now.open && before.open && now.tab !== before.tab && now.width === before.width) {
    if (inside || !focus || focus === document.body) return;
    opener = focus;
    void tick().then(() => tabButtons[now.tab]?.focus());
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
      if (!taken) tabButtons[tab]?.focus();
    } else if (!now.open && (inside || lost)) {
      const gone = opener;
      opener = null;
      if (gone?.isConnected) gone.focus();
      // Gone: "Changes N" holds the focus until the bar draws the same need again.
      else focusWhenDrawn(() => drawnAgain(gone), document.querySelector<HTMLElement>('[data-testid="centre-side"]'));
    } else if (now.open && (inside || lost))
      (now.width === "side" ? slot : over)?.querySelector<HTMLElement>("[data-width-toggle]")?.focus();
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
      if (beside !== inside && !beside.hasAttribute("inert")) {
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

{#snippet tabList()}
  <div
    class="seg"
    role="tablist"
    tabindex="-1"
    aria-label="Side"
    oncontextmenu={chooseTabs}
    onkeydown={(event) => isMenuKey(event) && chooseTabs(event)}
  >
    {#each tabs as each, index (each.id)}
      <button
        type="button"
        role="tab"
        id="{ids}-{each.id}"
        aria-selected={each.id === tab}
        aria-controls="{ids}-panel"
        tabindex={each.id === tab ? 0 : -1}
        data-testid="side-tab-{each.id}"
        bind:this={tabButtons[each.id]}
        onkeydown={(event) => tabKey(event, index)}
        title={each.label}
        onclick={() => set(pick(each.id))}
        ><Icon name={each.icon} small /><span class="visually-hidden">{each.label}</span
        >{#if each.id === "parts" && partWaits}<span class="warm-dot"></span
          ><span class="visually-hidden">, a part waits for you</span>{/if}{#if each.id === "changes" && scope === "task" && count > 0}<span class="n">{count}</span>{/if}</button
      >
    {/each}
  </div>
{/snippet}

{#snippet scopeSeg()}
  {#if info}
    <div class="seg" role="radiogroup" aria-label="Show files of">
      <!-- A task in the person's own folder has no copy: its half says "This task". -->
      {#each [["task", "Task", info.mode === "direct" ? "This task" : "Task's copy"], ["project", "Project", "Your project"]] as const as [id, name, full] (id)}
        <button
          type="button"
          role="radio"
          aria-checked={scope === id}
          aria-label={full}
          title={full}
          onclick={() => set({ scope: id })}>{name}</button
        >
      {/each}
    </div>
  {/if}
{/snippet}

<!-- What the open tab shows, in words, and whose files: the tabs above are icons alone. -->
{#snippet titleLine()}
  <!-- The tabs are icons alone, named on hover: no title repeats the name. -->
  {#if info}
    <div class="row named"><span class="spacer"></span>{@render scopeSeg()}</div>
  {/if}
{/snippet}

{#snippet widthToggle()}
  {@const full = side.width === "full"}
  <button
    type="button"
    class="btn quiet sm icon"
    data-width-toggle
    data-testid="side-{full ? 'collapse' : 'expand'}"
    title={full ? `Back beside the conversation (Esc, ${expandKeys})` : `Over the whole window (${expandKeys})`}
    aria-label={full ? "Collapse the side" : "Expand the side"}
    aria-keyshortcuts={isApple() ? "Meta+Shift+Enter" : "Control+Shift+Enter"}
    onclick={widen}><Icon name={full ? "collapse" : "expand"} small /></button
  >
{/snippet}

{#snippet closeButton()}
  <button
    type="button"
    class="btn quiet sm icon"
    title="Hide the side"
    aria-label="Hide the side"
    onclick={() => set({ open: false, width: "side" })}><Icon name="close" small /></button
  >
{/snippet}

{#snippet partChips()}
  <div class="parts">
    <PartPicker
      label="Parts"
      parts={[...folded.live, ...folded.done]}
      shown={talking}
      name={partName}
      hover={(each) => `${partHover(each)} · ${WORD[partWord(each)]}`}
      glyph={(each) => WORD_GLYPH[partWord(each)]}
      onpick={(each) => (sidePick.part = each)}
    />
  </div>
{/snippet}

{#snippet changesOf()}
  {#if changed.length > 1}
    <div class="parts">
      <PartPicker
        label="Changes of"
        parts={changed}
        {shown}
        name={partName}
        hover={partHover}
        count={(each) => changeCount([each], inbox.items)}
        onpick={(each) => (sidePick.part = each)}
      />
    </div>
  {/if}
{/snippet}

{#snippet partsOf(shownPart: SessionId | null)}
  <!-- One part's commands, or the whole task's ("All parts"). -->
  <div class="parts">
    <PartPicker
      label="Commands of"
      {parts}
      shown={shownPart}
      all="All parts"
      name={partName}
      hover={partHover}
      onpick={(each) => (sidePick.part = each)}
    />
  </div>
{/snippet}

{#snippet body()}
  <div class="body" role="tabpanel" id="{ids}-panel" aria-labelledby="{ids}-{tab}" data-testid="side-body" data-scroll-fallback>
    {#if tab === "parts" && talkingInfo}
      {@render partChips()}
      {#key talkingInfo.id}<PartChat session={talkingInfo} />{/key}
    {:else if tab === "changes"}
      {#if scope === "task" && review}{@render changesOf()}<div class="fill"><ReviewTab {review} /></div>{:else}<div
          class="fill"
          data-testid="side-code"
          data-bleed
          {@attach codeHost.node ? codeSlot : undefined}
        ></div>{/if}
    {:else if tab === "files"}
      {#if scope === "task" && shown}{@render changesOf()}<div class="fill task-code-place" data-bleed><TaskCode session={shown} /></div>{:else}<div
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
            {#if parts.length > 1}{@render partsOf(commandsOf.length === 1 ? (commandsOf[0] ?? null) : null)}{/if}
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
            onsetup={() => set({ scope: "project" })}
          /></div>
      {:else}
        <div class="pad"><ServersPanel /></div>
      {/if}
    {:else if tab === "logs" && project}
      <div class="pad held"><Logs {project} session={scope === "task" ? (info?.id ?? null) : null} /></div>
    {:else if tab === "data" && project}
      <div class="pad held"><Data {project} session={scope === "task" ? (info?.id ?? null) : null} /></div>
    {:else if tab === "monitor"}
      <div class="pad"><Monitor info={scope === "task" ? info : null} {project} /></div>
    {:else if tab === "simulator" && simulator}
      <div class="pad held"><SimulatorPanel status={simulator} {project} onchanged={() => void findSimulators(project)} /></div>
    {:else if scope === "task" && info}
      <div class="pad"><DidAlone session={info} onlog={() => set({ scope: "project" })} /></div>
    {:else}
      <AuditLog />
    {/if}
  </div>
{/snippet}

{#if side.open}
  <aside class="side" aria-label={label} bind:this={slot} data-testid="side">
    <div class="head">
      <div class="row">
        {@render tabList()}{@render widthToggle()}{@render closeButton()}
      </div>
      {@render titleLine()}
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
      aria-label="{info?.title ?? 'Your project'}: {tabs.find((t) => t.id === tab)?.label}"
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
          {@render tabList()}
          <h2 class="title" title={info?.title ?? "Your project"}>{info?.title ?? "Your project"}</h2>
          {@render widthToggle()}{@render closeButton()}
        </div>
        {@render titleLine()}
      </div>
      {@render body()}
      {#if dock && info && tab === "changes" && scope === "task"}<div class="dock">{@render dock()}</div>{/if}
    </div>
  {/if}
{/if}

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
  .spacer {
    flex: 1;
  }
  /* Expand and close keep to the right without a spacer: its two gaps would push close onto a line of its own
     at the side's least width. */
  .side .row > :global([data-width-toggle]) {
    margin-inline-start: auto;
  }
  /* The way back keeps its words and key; the title gives way. */
  .back {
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
  .seg {
    flex: 0 1 auto;
    min-width: 0;
  }
  /* Each tab is its icon alone, the open one filled, all one width so none moves when another opens
     (its name is read out and shows on hover; owner, 2026-12-04, design-leads 4A). */
  .seg > [role="tab"] {
    min-width: calc(var(--ctl-sm) - 4px);
    padding-inline: var(--sp-1);
  }
  /* With its count beside the icon, the filled tab keeps --sp-2 at both ends (tests/e2e/insets.ts). */
  .seg > [role="tab"]:has(.n) {
    padding-inline: var(--sp-2);
  }
  .seg > [role="radio"] {
    padding-inline: var(--sp-2);
  }
  /* The part picker's place (PartPicker): one line, --pad-panel from the side's edges. */
  .parts {
    flex: none;
    padding: var(--sp-2) var(--pad-panel) 0;
  }
  /* Inside .pad (Terminal) the line already stands --pad-panel from the edge: it lines up with the text under it, --sp-3 above it. */
  .pad > .parts {
    padding: 0 0 var(--sp-3);
  }
  /* Something of a part waits for the person: a warm dot on the Parts tab, its word read out beside it. */
  .warm-dot {
    flex: none;
    width: 7px;
    height: 7px;
    background: var(--warn);
    border-radius: var(--r-pill);
  }
  .n {
    flex: none;
    color: var(--text-2);
    font: var(--t-caption);
    font-variant-numeric: tabular-nums;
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
