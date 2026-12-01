<script lang="ts" module>
import { registerContextKeys } from "../keys/context-keys";

// This panel's own keys, for Settings > Keyboard; the panel handles them itself.
registerContextKeys(
  [
    { keys: "Y", title: "Allow" },
    { keys: "N", title: "Deny" },
    { keys: "Shift+N", title: "Deny and explain" },
    { keys: "Up/Down", title: "Previous or next request" },
    { keys: "Escape", title: "Leave the request waiting" },
  ].map((key) => ({ ...key, where: "Approvals" })),
);
</script>

<script lang="ts">
// Pending permission requests, oldest first. Keyboard: Alt+Shift+A (Mod+Shift+A
// in the desktop app) jumps here; on a focused card Y allows, N denies,
// Shift+N denies with a message, arrows move between cards, Escape goes back.
//
// Nothing is answered by accident:
// - focus never moves here from elsewhere;
// - a request is answerable only ARM_MS after it appeared, after the previous
//   answer and after any card moved (a request left the list or the list
//   was reloaded in another order), and the
//   buttons look disabled exactly as long as they are;
// - one key press answers at most one request: auto-repeat is ignored and the
//   next answer needs the key released first;
// - nothing is allowed unseen: Allow counts only once the card's head (who
//   asks, and any sandbox warning) and most of the request's details (or its
//   action, without details) have been in sight; before that a press scrolls
//   the missing part into view and waits again.
import { tick, untrack } from "svelte";
import type { Attachment } from "svelte/attachments";
import { SvelteMap, SvelteSet } from "svelte/reactivity";
import { hints } from "../agents/hints.svelte";
import { sandboxGaps, sandboxState } from "../agents/sandbox";
import { agentSessions } from "../agents/sessions.svelte";
import { MODE_WORDS } from "../agents/task-mode";
import { claudeAccounts } from "../agents/setup/claude-accounts.svelte";
import { registerCommand } from "../keys/commands";
import { formatShortcut, inBrowserTab, isApple, liveKeys } from "../keys/shortcut";
import type { Decision, PermissionId, PermissionRequest, Project, ProjectId, SessionId } from "../lib/protocol";
import { READ_FOLDER } from "../policy/folders";
import { useOvra } from "../shell/context";
import { typed } from "../shell/menu";
import { cardBody } from "./body";
import { describeTool, KEY_TOOL, PUSH_TOOL, pushScope, verbAndObject } from "./describe";
import { focusMode } from "../focus/mode.svelte";
import { approvalPlace, placeIn } from "./place.svelte";
import { ARM_MS, approvalQueue, HOLD_MS } from "./queue.svelte";
import { type PathScope, pathScopes, sameFolder } from "./scope";

const { transport, workspace } = useOvra();
const queue = approvalQueue(transport);
const sessions = agentSessions(transport);
const accounts = claudeAccounts(transport);

let now = $state(Date.now());
/** The last answer or the last time a request left the list. */
let quietFrom = $state(0);
/** A key answered and has not been released yet. */
let keyHeld = $state(false);
/**
 * The last request was answered by key: focus goes back where it was once
 * that key is up ("now"), so a held key types nothing there; to a text field
 * only HOLD_MS later and only while nothing waits ("later"), so the next Y
 * is not typed into it.
 */
let giveBack: "now" | "later" | null = null;
let holdTimer: ReturnType<typeof setTimeout> | undefined;
/** When the last answer went out, `Date.now()`: Y and N stay out of text fields for HOLD_MS. */
let answeredAt = -Infinity;
/** The pointer, not the keyboard, put focus on a card: the window is not dimmed for it. */
let pointed = $state(false);
let denying = $state<string | null>(null);
let note = $state("");
let list = $state<HTMLElement>();
let heading = $state<HTMLElement>();
let section = $state<HTMLElement>();
let returnTo: HTMLElement | null = null;
/** Every request has its card, not only the oldest; until nothing waits. */
let showAll = $state(false);
/** Requests after the first whose details the person opened. */
const opened = new SvelteSet<PermissionId>();
/** Said to screen readers: what a jump to a request found. */
let notice = $state("");
/** Requests whose details have been in sight, so Allow may count. */
const seen = new SvelteSet<PermissionId>();
/** Cards whose Details (or sandbox gaps) are open. */
const extraOpen = new SvelteSet<PermissionId>();
/** Requests whose head (who asks, sandbox warnings) has been in sight. */
const headSeen = new SvelteSet<PermissionId>();
/** A note on one card: why a press did not answer. */
let said = $state<{ id: PermissionId; text: string } | null>(null);
/** The card that itself has focus: only there do Y and N answer, so only there are they shown. */
let keysOn = $state<PermissionId | null>(null);
const projects = new SvelteMap<ProjectId, Project>();
/** Projects already asked for, so a project the core does not know is asked once. */
const requested = new Set<ProjectId>();

/**
 * The task whose conversation shows the cards, or null: the column's top
 * shows them all. Only this task's requests (and its parts') are on screen
 * there; the others wait behind one line that opens them.
 */
const inTask = $derived.by((): SessionId | null => {
  const task = approvalPlace.task;
  return task && approvalPlace.slot && approvalPlace.roomy && !approvalPlace.float ? taskOf(task) : null;
});
/** A request's task could not open from the line below: every card shows at the column's top, until nothing waits. */
let wide = $state(false);
/**
 * Tasks with no task open, the new-task box beside the list: one line says
 * how many tasks need you and opens the oldest, so nothing in the list moves.
 */
const compact = $derived(!inTask && approvalPlace.start !== null && !approvalPlace.float && !wide);
const shownRequests = $derived(
  compact
    ? []
    : inTask
      ? queue.pending.filter((r) => r.project === workspace.project?.id && taskOf(r.session) === inTask)
      : queue.pending,
);
/** Requests of other tasks while one task is open. */
const elsewhere = $derived(queue.pending.filter((r) => !shownRequests.includes(r)));
/** Nothing waits here and nothing to report: the section takes no space. */
const idle = $derived(shownRequests.length === 0 && elsewhere.length === 0 && !queue.error && !notice);

const armedAt = (id: string): number => Math.max(queue.arrived.get(id) ?? 0, quietFrom) + ARM_MS;
/** The one test for both the look of the buttons and whether a press counts. */
const armed = (id: string): boolean => !keyHeld && now >= armedAt(id) && !queue.answering.has(id);
/** Allow also needs the details to have been in sight, and no denial being written for it. */
const allowable = (id: PermissionId): boolean => armed(id) && seen.has(id) && headSeen.has(id) && denying !== id;

/** Said to screen readers only: the Allow button's fill shows the wait. */
const EARLY = "Ready in a moment — read the request first.";
/** Allow pressed while a denial is being written for the same request. */
const DENYING = "Cancel the denial to allow.";
/** A lone Y or N typed into an empty text field elsewhere while a request waits. */
const TYPED_END = " Click the card first.";
const typedNote = (letter: string): string =>
  `"${letter}" went into the text box: ${letter.toUpperCase()} answers only when this card has focus.${TYPED_END}`;
const UNSEEN = "Scrolled to the request: read it, then allow.";
/** Y or N pressed for a request that arrived after the last answer, before anyone read it. */
const newFirst = (): string =>
  `New request: press ${formatShortcut(liveKeys("Mod+Shift+A", inBrowserTab()), isApple())} to read it first.`;
/** In sight: most of it (a clipped last line still counts), or this many pixels of a taller one. */
const SEEN_RATIO = 0.75;
const SEEN_PX = 120;

/** Adds a request to `into` once the element (its details or its head) is in sight. */
function watch(into: SvelteSet<PermissionId>, id: PermissionId): Attachment<HTMLElement> {
  return (element) => {
    // No observer, no way to tell: the request is never counted as seen.
    if (typeof IntersectionObserver === "undefined") return;
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (!entry.isIntersecting) continue;
          if (entry.intersectionRatio >= SEEN_RATIO || entry.intersectionRect.height >= SEEN_PX) into.add(id);
        }
      },
      { threshold: [0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1] },
    );
    observer.observe(element);
    return () => observer.disconnect();
  };
}

/** Adds every one of `ids` to `into` once the element is in sight. */
function watchAll(into: SvelteSet<PermissionId>, ids: PermissionId[]): Attachment<HTMLElement> {
  return (element) => {
    const stops = ids.map((id) => watch(into, id)(element));
    return () => {
      for (const stop of stops) if (typeof stop === "function") stop();
    };
  };
}

/** Scrolls a card into view from its top, then its details; in a short
 * column its head stays in sight above them (it sticks to the top). */
function scrollToDetails(target: HTMLElement): void {
  target.scrollIntoView?.({ block: "start" });
  target.querySelector("[data-details]")?.scrollIntoView?.({ block: "nearest" });
}

/** Focuses a card and scrolls it into view, not just its first line. */
async function bringUp(target: HTMLElement): Promise<void> {
  target.focus({ preventScroll: true });
  // Focus opens a card's details; scroll once they are there.
  await tick();
  scrollToDetails(target);
}

function quiet(): void {
  quietFrom = Date.now();
  now = quietFrom;
}

// Re-render when the next request becomes answerable.
$effect(() => {
  const waits = queue.pending.map((r) => armedAt(r.id)).filter((t) => t > now);
  if (waits.length === 0) return;
  const timer = setTimeout(() => (now = Date.now()), Math.max(0, Math.min(...waits) - Date.now()));
  return () => clearTimeout(timer);
});

// A card that moves (or leaves) puts another one under the pointer.
let shown: PermissionId[] = [];
$effect(() => {
  const ids = visible.map((r) => r.id);
  untrack(() => {
    if (shown.some((id, i) => ids[i] !== id)) quiet();
    for (const id of opened) if (!ids.includes(id)) opened.delete(id);
    for (const set of [seen, headSeen, extraOpen]) for (const id of set) if (!ids.includes(id)) set.delete(id);
    if (said && !ids.includes(said.id)) said = null;
  });
  shown = ids;
});

$effect(() => {
  const release = () => {
    // The next card arms ARM_MS after the key that answered comes up.
    if (keyHeld) quiet();
    keyHeld = false;
    if (giveBack === "now" && document.activeElement === heading) leave();
    else if (giveBack === "later") holdThenLeave();
    giveBack = null;
  };
  window.addEventListener("keyup", release);
  // A key released in another window sends no keyup here; held keys only repeat, which is ignored.
  window.addEventListener("blur", release);
  return () => {
    window.removeEventListener("keyup", release);
    window.removeEventListener("blur", release);
    clearTimeout(holdTimer);
  };
});

/** Y or N typed into a text field just after an answer was meant for a request: never typed. */
$effect(() => {
  const guard = (event: KeyboardEvent) => {
    if (!isTextField(event.target) || section?.contains(event.target)) return;
    const letter = typed(event);
    if (said && said.text.endsWith(TYPED_END)) said = null;
    if (letter !== "y" && letter !== "n") return;
    if (Date.now() - answeredAt >= HOLD_MS) {
      // Typing stays typing; a lone letter in an empty field was likely meant for the card, so say where it went.
      const first = visible[0];
      if (first && !event.repeat && !event.shiftKey && fieldText(event.target) === "")
        said = { id: first.id, text: typedNote(letter) };
      return;
    }
    event.preventDefault();
    if (queue.pending.length > 0) notice = newFirst();
  };
  window.addEventListener("keydown", guard, true);
  return () => window.removeEventListener("keydown", guard, true);
});

function fieldText(field: HTMLElement): string {
  return field instanceof HTMLTextAreaElement || field instanceof HTMLInputElement
    ? field.value
    : (field.textContent ?? "");
}

function isTextField(target: EventTarget | null): target is HTMLElement {
  if (target instanceof HTMLTextAreaElement) return true;
  if (target instanceof HTMLInputElement)
    return !["button", "checkbox", "radio", "submit", "reset"].includes(target.type);
  return target instanceof HTMLElement && target.isContentEditable;
}

/** Focus waits on the heading HOLD_MS more, then goes back unless a request came meanwhile. */
function holdThenLeave(): void {
  clearTimeout(holdTimer);
  holdTimer = setTimeout(() => {
    if (document.activeElement === heading && shownRequests.length === 0) leave();
  }, HOLD_MS);
}

// Project names and folders for the cards.
$effect(() => {
  const missing = queue.pending.filter((r) => !projects.has(r.project) && !requested.has(r.project));
  if (missing.length === 0) return;
  for (const r of missing) requested.add(r.project);
  untrack(() => {
    transport
      .call({ method: "projects.list" })
      .then(({ data }) => {
        for (const project of data) projects.set(project.id, project);
      })
      .catch(() => {});
  });
});

$effect(() =>
  registerCommand({ id: "approvals.focus", title: "Go to pending approvals", keys: "Mod+Shift+A", run: enter }),
);

// The cards moved (into a task, or back to the column): what is under the pointer now waits again.
// A card that had focus may have left without a focusout.
$effect(() => {
  void inTask;
  void compact;
  void approvalPlace.slot;
  void approvalPlace.float;
  // Tasks and Code lay the cards out anew (and Tasks shows a folded Agents column).
  void focusMode.on;
  untrack(() => {
    quiet();
    if (queue.focused && !section?.contains(document.activeElement)) queue.focused = null;
  });
});

// In a task the cards sit between the conversation and the reply box, which
// grow and shrink: when the cards move on screen, they wait again. What
// changes size around them is watched (the task view's parts and the cards
// themselves), and the first card's top compared after each change.
/** The boxes laid out in `parent`, looking through wrappers without a box of their own (display: contents). */
function boxes(parent: Element): Element[] {
  return [...parent.children].flatMap((child) =>
    getComputedStyle(child).display === "contents" ? boxes(child) : [child],
  );
}
/** The nearest ancestor with a box of its own. */
function container(node: Element): Element | null {
  let at = node.parentElement;
  while (at && getComputedStyle(at).display === "contents") at = at.parentElement;
  return at;
}

$effect(() => {
  const around = section ? container(section) : null;
  if (!inTask || shownRequests.length === 0 || !around || typeof ResizeObserver === "undefined") return;
  const firstTop = () => cards()[0]?.getBoundingClientRect().top ?? 0;
  let top = firstTop();
  const observer = new ResizeObserver(() => {
    const now = firstTop();
    // A move the person makes inside a card (Deny and explain opens its
    // box, which pushes the card up) does not count: they are acting on it.
    if (Math.abs(now - top) >= 1 && !section?.contains(document.activeElement)) untrack(quiet);
    top = now;
  });
  for (const part of [...boxes(around), ...(list ? [list] : [])]) observer.observe(part);
  return () => observer.disconnect();
});

/**
 * Brings the request's own place on screen: its task when another task is
 * open (or the list, for a request of another project). Resolves once the
 * cards have moved there.
 */
async function goTo(request: PermissionRequest): Promise<void> {
  if (shownRequests.includes(request)) return;
  const open = approvalPlace.open;
  if (!open) return;
  open(request.project === workspace.project?.id ? taskOf(request.session) : null);
  await tick();
  await tick();
  // The task could not open (not listed yet): the list shows every request instead.
  if (!shownRequests.includes(request)) {
    wide = true;
    open(null);
    await tick();
    await tick();
  }
}

$effect(() => {
  queue.revealer = async (id) => {
    remember();
    const request = queue.pending.find((r) => r.id === id);
    if (request) await goTo(request);
    if (queue.hidden) await show();
    if (!card(id) && visible.some((r) => r.id === id)) await showMore();
    const target = card(id);
    // Never another request instead: a key press meant for this one would answer it.
    const behind = queue.pending.some((r) => r.id === id);
    notice = target
      ? ""
      : behind
        ? "That request waits behind an identical one."
        : "That request was already answered.";
    if (target) await bringUp(target);
    else heading?.focus();
  };
  return () => {
    queue.revealer = null;
  };
});

function cards(): HTMLElement[] {
  return [...(list?.querySelectorAll<HTMLElement>("[data-request]") ?? [])];
}

function card(id: PermissionId): HTMLElement | undefined {
  return cards().find((c) => c.dataset.request === id);
}

function remember(): void {
  const active = document.activeElement;
  if (active instanceof HTMLElement && !list?.contains(active) && active !== heading) returnTo = active;
}

async function enter(): Promise<void> {
  remember();
  pointed = false;
  notice = "";
  const oldest = queue.pending[0];
  if (oldest && shownRequests.length === 0) await goTo(oldest);
  if (queue.hidden) await show();
  const first = cards()[0];
  if (first) await bringUp(first);
  else heading?.focus();
}

async function show(): Promise<void> {
  queue.hidden = false;
  await tick();
}

/** Cards appear under the first one, where the pointer may be: answers wait again. */
async function showMore(): Promise<void> {
  showAll = true;
  quiet();
  await tick();
}

// Once nothing waits, the next request starts with the oldest card shown, not hidden.
$effect(() => {
  if (queue.pending.length > 0) return;
  showAll = false;
  queue.hidden = false;
  wide = false;
});
// A task opened: the next new-task box has its one line again.
$effect(() => {
  if (inTask) wide = false;
});

/** Opens the oldest request's task from the one line; the line goes, so focus goes to its card. */
async function openOldest(): Promise<void> {
  const oldest = elsewhere[0];
  if (!oldest) return;
  remember();
  await goTo(oldest);
  const first = cards()[0];
  if (first) await bringUp(first);
}

/** Only the first request shows its details at once, so a few requests leave room for the agents. */
function isOpen(id: PermissionId): boolean {
  return visible[0]?.id === id || opened.has(id);
}

/** Shows a request's details; the cards below move, so answers wait again. */
function expand(id: PermissionId): void {
  if (isOpen(id)) return;
  opened.add(id);
  quiet();
}

function leave(): void {
  clearTimeout(holdTimer);
  giveBack = null;
  // What the heading said was about this visit.
  notice = "";
  if (returnTo?.isConnected) returnTo.focus();
  else if (document.activeElement instanceof HTMLElement && section?.contains(document.activeElement))
    document.activeElement.blur();
  returnTo = null;
}

/** Scrolls what was not in sight yet into view; what moved under the pointer waits again. */
function showUnseen(request: PermissionRequest): void {
  const target = card(request.id);
  if (target && !seen.has(request.id)) scrollToDetails(target);
  else target?.scrollIntoView?.({ block: "start" });
  said = { id: request.id, text: UNSEEN };
  quiet();
}

async function answer(
  request: PermissionRequest,
  decision: Decision,
  message?: string,
  byPointer = false,
  always = false,
): Promise<void> {
  if (!armed(request.id)) return;
  if (decision === "allow" && denying === request.id) {
    said = { id: request.id, text: DENYING };
    return;
  }
  // Nothing is allowed unseen: the first press shows what it would allow.
  if (decision === "allow" && !isOpen(request.id)) {
    expand(request.id);
    return;
  }
  if (decision === "allow" && !(seen.has(request.id) && headSeen.has(request.id))) {
    showUnseen(request);
    return;
  }
  said = null;
  // Only a request already on screen may take the focus next: one that
  // arrives while the answer is on its way was never seen.
  const before = visible.map((r) => r.id);
  const index = before.indexOf(request.id);
  notice = "";
  const focused = list?.contains(document.activeElement) ?? false;
  quiet();
  const sent = await queue.answer(request.id, decision, message, always);
  if (!sent) return;
  answeredAt = Date.now();
  hints.mark("answered");
  if (denying === request.id) {
    denying = null;
    note = "";
  }
  await tick();
  if (!focused) return;
  const onScreen = [...before.slice(index + 1), ...before.slice(0, index).reverse()];
  const next = onScreen.map(card).find((c) => c !== undefined);
  if (next) next.focus();
  // With nothing seen left, focus goes back to where the person was, so the
  // empty section does not stay over the agents; after a key, only once
  // that key is up. Without a place to go back to, keys stay on the
  // heading. A request that arrives later is never focused on its own:
  // typing must not land on it. Nor in a text field: the next Y would be
  // typed there, so focus waits on the heading a moment longer.
  else if (byPointer) leave();
  else {
    heading?.focus();
    if (!returnTo?.isConnected) return;
    if (isTextField(returnTo)) {
      if (keyHeld) giveBack = "later";
      else holdThenLeave();
    } else if (keyHeld) giveBack = "now";
    else leave();
  }
}

/** Answers from a click; one too early says why instead of doing nothing. `always` adds the offered rule. */
function answerByClick(event: MouseEvent, request: PermissionRequest, decision: Decision, always = false): void {
  if (!armed(request.id)) {
    said = { id: request.id, text: EARLY };
    void revealNote(request.id);
    return;
  }
  // `detail` is 0 for a click from Enter or Space on the button.
  void answer(request, decision, undefined, event.detail > 0, always);
}

/** Keeps a card's Allow button (and its fill) in sight; if that moved the buttons, they wait again. */
async function revealNote(id: PermissionId): Promise<void> {
  await tick();
  const allow = card(id)?.querySelector<HTMLElement>("button.allow");
  const row = allow?.parentElement;
  if (!allow || !row) return;
  const before = row.getBoundingClientRect().top;
  allow.scrollIntoView?.({ block: "nearest" });
  if (row.getBoundingClientRect().top !== before) quiet();
}

/** Answers from a key press: at most one answer per press; one too early says why, as a click does. */
function answerByKey(event: KeyboardEvent, request: PermissionRequest, decision: Decision, message?: string): void {
  if (event.repeat || keyHeld) return;
  if (!armed(request.id)) {
    said = { id: request.id, text: EARLY };
    void revealNote(request.id);
    return;
  }
  // `answer` checks `armed` before its first await, so mark the key after.
  void answer(request, decision, message);
  keyHeld = true;
}

async function openDeny(request: PermissionRequest): Promise<void> {
  denying = request.id;
  note = "";
  await tick();
  card(request.id)?.querySelector<HTMLTextAreaElement>("textarea")?.focus();
}

function closeDeny(): void {
  denying = null;
  if (said?.text === DENYING) said = null;
}

function onKeydown(event: KeyboardEvent, request: PermissionRequest): void {
  if (event.target instanceof HTMLTextAreaElement) {
    if (event.code === "Escape") {
      event.preventDefault();
      closeDeny();
      card(request.id)?.focus();
    } else if (
      (event.code === "Enter" || event.code === "NumpadEnter") &&
      !event.shiftKey &&
      !(event.isComposing || event.keyCode === 229)
    ) {
      // Enter sends, as in the task box; Shift+Enter is a new line.
      event.preventDefault();
      answerByKey(event, request, "deny", note.trim() || undefined);
    }
    return;
  }
  // Return never allows, not even on a focused Allow button: Space, a click or Y do.
  if (
    event.target instanceof HTMLButtonElement &&
    (event.target.classList.contains("allow") || event.target.classList.contains("always")) &&
    (event.code === "Enter" || event.code === "NumpadEnter")
  ) {
    event.preventDefault();
    return;
  }
  // Buttons answer by click (Enter, Space); everything else is the card's.
  if (event.target instanceof HTMLButtonElement && (event.code === "Enter" || event.code === "Space")) return;
  if (event.ctrlKey || event.metaKey || event.altKey || event.isComposing) return;
  const all = cards();
  const at = all.findIndex((c) => c.dataset.request === request.id);
  // Y and N answer only on the card itself, never from a control inside it.
  const onCard = event.target === event.currentTarget;
  // Y and N by the letter typed (on QWERTZ the key labelled Y), else by
  // the physical key on a non-Latin layout, as the menus and shortcuts do.
  const letter = typed(event);
  const handled = (() => {
    switch (letter ? `Key${letter.toUpperCase()}` : event.code) {
      case "KeyY":
        if (event.shiftKey || !onCard) return false;
        answerByKey(event, request, "allow");
        return true;
      case "KeyN":
        if (!onCard) return false;
        if (event.shiftKey) {
          if (!event.repeat) void openDeny(request);
        } else answerByKey(event, request, "deny");
        return true;
      case "ArrowDown":
        if (at === all.length - 1 && more > 0)
          void showMore().then(() => {
            const next = cards()[at + 1];
            if (next) void bringUp(next);
          });
        else all[Math.min(at + 1, all.length - 1)]?.focus();
        return true;
      case "ArrowUp":
        all[Math.max(at - 1, 0)]?.focus();
        return true;
      case "Escape":
        leave();
        return true;
      default:
        return false;
    }
  })();
  if (handled) event.preventDefault();
}

/** Whether the agent's title only repeats what the card already shows. */
function repeats(title: string, request: PermissionRequest, action: string): boolean {
  const record = typeof request.input === "object" && request.input !== null ? request.input : {};
  return action.includes(title) || Object.values(record).some((v) => v === title);
}

/** The folder paths are judged against, and what to call it. */
function folderOf(request: PermissionRequest, project: Project | undefined): { path: string | null; name: string } {
  const path = request.cwd ?? project?.root ?? null;
  if (path === null) return { path, name: "a project" };
  const own = project !== undefined && sameFolder(path, project.root);
  // Anywhere else is the task's separate copy of the project (its worktree).
  return { path, name: own ? "the project" : "the separate copy" };
}

/** A warning when the runtime said the session runs without a sandbox, or
 * in one with an open network; unknown sessions say nothing. */
function sandboxWarning(session: SessionId): string | null {
  const info = sessions.byId.get(session);
  const state = info ? sandboxState(info) : null;
  if (state?.kind === "none") return "No sandbox";
  if (state?.kind === "sandboxed" && state.report.network === "open") return "Network open";
  return null;
}

/** What the session's sandbox does not cover; null without gaps. */
function gapsOf(session: SessionId): string | null {
  const info = sessions.byId.get(session);
  return info ? sandboxGaps(sandboxState(info), false) : null;
}

/** A worker acts on its own copy of the project, not on the project itself. */
function workerCopy(session: SessionId): string {
  const role = sessions.roles.get(session);
  const branch = role?.kind === "worker" ? role.branch : "";
  return `${MODE_WORDS.own.label}, branch ${branch}`;
}

/** "Sandboxed" once the runtime said so; warnings above say the rest. */
function sandboxFact(session: SessionId): string | null {
  const info = sessions.byId.get(session);
  return info && sandboxState(info).kind === "sandboxed" ? "Sandboxed" : null;
}

const PROVIDERS: Record<string, string> = { bedrock: "Bedrock", vertex: "Vertex AI", foundry: "Foundry" };

/** Who pays for what is allowed, in a word or two ("Billed to …" is its tooltip); an API key is a warning. */
function billedTo(session: SessionId): { text: string; key: boolean } | null {
  const info = sessions.byId.get(session);
  const billing = info?.billing;
  if (!info || !billing) return null;
  const payer =
    billing.kind === "subscription"
      ? "Claude plan"
      : billing.kind === "api_key"
        ? "API key"
        : (PROVIDERS[billing.provider] ?? (billing.provider || "cloud account"));
  const account = accounts.list.length > 1 ? ` (${accounts.name(info.account)})` : "";
  return { text: `${payer}${account}`, key: billing.kind === "api_key" };
}

/** The task a request belongs to: a worker's coordinator, else its own session. */
function taskOf(session: SessionId): SessionId {
  const role = sessions.roles.get(session);
  return role?.kind === "worker" ? (role.coordinator ?? session) : session;
}

/** Requests that would do exactly the same: one card answers them, one at a time. */
const sameAs = (a: PermissionRequest, b: PermissionRequest): boolean =>
  a.project === b.project &&
  a.tool === b.tool &&
  a.cwd === b.cwd &&
  JSON.stringify(a.input) === JSON.stringify(b.input);

type Billed = { text: string; key: boolean };
type Group = { key: string; requests: PermissionRequest[]; stacks: PermissionRequest[][] };

/** Requests by task, oldest first; identical ones stack behind the oldest, which alone is on screen. */
const groups = $derived.by((): Group[] => {
  const out: Group[] = [];
  for (const request of shownRequests) {
    const key = `${request.project} ${taskOf(request.session)}`;
    let group = out.find((g) => g.key === key);
    if (!group) {
      group = { key, requests: [], stacks: [] };
      out.push(group);
    }
    group.requests.push(request);
    const stack = group.stacks.find((s) => s[0] && sameAs(s[0], request));
    if (stack) stack.push(request);
    else group.stacks.push([request]);
  }
  return out;
});
/** The requests with a card, in screen order. */
const visible = $derived(groups.flatMap((g) => g.stacks.flatMap((s) => s.slice(0, 1))));
/** Only the oldest card is shown until the person asks for the rest: the agents keep their room. */
const onScreen = $derived.by((): Group[] => {
  const [lead] = groups;
  const stack = lead?.stacks[0];
  if (showAll || !lead || !stack || visible.length <= 1) return groups;
  return [{ key: lead.key, requests: stack, stacks: [stack] }];
});
/** Requests behind the "more" line. */
const more = $derived(shownRequests.length - onScreen.reduce((n, g) => n + g.requests.length, 0));
/** The tasks behind "N other tasks need you", oldest request first. */
const otherTasks = $derived([...new Set(elsewhere.map((r) => `${r.project} ${taskOf(r.session)}`))].length);

/** Who asks for a group: the task, or the session itself. */
function groupName(first: PermissionRequest): string {
  const lead = taskOf(first.session);
  return sessions.byId.has(lead) ? sessions.name(lead) : sessions.name(first.session);
}

/** The group's head: the task, and its project when that is not this window's. */
function who(first: PermissionRequest, project: Project | undefined): string {
  const name = groupName(first);
  return first.project === workspace.project?.id ? name : `${name} · ${project?.name ?? "unknown project"}`;
}

/** Facts every request of a group shares, said once: sandbox warnings and who pays. */
function shared(requests: PermissionRequest[]): { warnings: string[]; sandboxed: boolean; billed: Billed[] } {
  const ids = [...new Set(requests.map((r) => r.session))];
  const warnings = [...new Set(ids.map(sandboxWarning).filter((w): w is string => w !== null))];
  const billed = ids.map(billedTo).filter((b): b is Billed => b !== null);
  return {
    warnings,
    sandboxed: warnings.length === 0 && ids.every((id) => sandboxFact(id) !== null),
    billed: billed.filter((b, i) => billed.findIndex((o) => o.text === b.text) === i),
  };
}

/** Beside "Always allow" for a key: what it means, and where it is undone. */
const ALWAYS_KEY_NOTE = "Every agent in this project will use this key without asking. You can turn this off in Settings > Keys.";

/** Under Details when the card offers no "Always allow" because the agent is not contained. */
const NO_ALWAYS_NOTE = "Always allow needs a sandbox, or \"Also without a sandbox\" in Settings > Safety.";

/** Beside "Always allow" for an agent no sandbox contains. */
const ALWAYS_UNCONTAINED_NOTE = "Not contained: it runs with your access.";

/** Beside "Always allow" for a command: the rule covers the command, not what it runs. */
const ALWAYS_BASH_NOTE = "Runs what this project's scripts say; the sandbox still applies.";

/**
 * The rule "Always allow" would add, as the core offers it; never for a path the card cannot place
 * inside the folder (the core checks this too), except the folder a read outside it names.
 */
function alwaysOf(request: PermissionRequest, scopes: PathScope[]): string | null {
  const rule = request.always;
  // Offered only with turning saved answers on: not a plain "Always allow".
  if (request.always_needs_saved_answers) return null;
  // A folder outside the project is what reading it always names.
  if (rule?.tool === READ_FOLDER) return rule.match ?? null;
  if (!rule?.match || scopes.some((s) => s.scope !== "inside")) return null;
  return rule.match;
}
</script>

{#snippet icon(d: string)}
  <svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><path {d} /></svg>
{/snippet}

<!-- Nothing to say: the section takes no space and is out of sight (screen
     readers still find it, though in a task not as a region). Focus in it (the shortcut, the last answer) shows
     it over the agents, so nothing below moves when focus leaves again.
     While a request has focus from the keyboard, a scrim dims the rest of
     the window; the pointer and key listeners only note which one it was. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section
  class="approvals"
  class:idle
  class:in-task={inTask !== null}
  class:compact
  class:has-cards={shownRequests.length > 0}
  class:collapsed={queue.hidden && !inTask}
  class:keyed={!pointed}
  bind:this={section}
  onpointerdown={() => (pointed = true)}
  onkeydown={() => (pointed = false)}
  aria-labelledby={idle && inTask ? undefined : "approvals-heading"}
  data-testid="approvals"
  data-task={inTask}
  data-elsewhere={elsewhere.length > 0 ? elsewhere.length : undefined}
  {@attach placeIn(inTask ? approvalPlace.slot : compact ? approvalPlace.start : approvalPlace.float)}
>
  <div class="body">
  <div class="head">
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <!-- In a task it sits under the task's own heading (h3), one level down. -->
  <h2
    id="approvals-heading"
    aria-level={inTask ? 4 : undefined}
    tabindex="-1"
    bind:this={heading}
    onkeydown={(event) => {
      const letter = typed(event);
      if (event.code === "Escape") leave();
      else if (event.code === "ArrowDown") {
        event.preventDefault();
        cards()[0]?.focus();
      } else if (letter === "y" || letter === "n") {
        // Meant for a request, but none here was read: say so, answer nothing.
        event.preventDefault();
        if (queue.pending.length > 0) notice = newFirst();
      }
    }}
  >
    Approvals{#if shownRequests.length > 0}{" "}<span class="count">({shownRequests.length} waiting)</span>{/if}
  </h2>
  {#if shownRequests.length > 0 && !inTask}
    <button
      type="button"
      class="btn quiet sm toggle"
      aria-expanded={!queue.hidden}
      aria-controls="approvals-list"
      onclick={() => (queue.hidden = !queue.hidden)}>{queue.hidden ? "Show" : "Hide"}</button
    >
  {/if}
  </div>
  <p class="notice" aria-live="polite" data-testid="approvals-notice">{notice}</p>
  {#if queue.error}
    <p class="error" role="alert">{queue.error}</p>
  {/if}
  {#if shownRequests.length === 0 && !((inTask || compact) && otherTasks > 0)}
    <!-- In a task or beside the new-task box, the line to the tasks' requests says enough. -->
    <p class="empty">Nothing waits for your approval.</p>
  {/if}
  <!-- The keys show on the buttons; screen readers hear them with each request. -->
  {#if shownRequests.length > 0}
    <p class="sr-only" id="approvals-keys">Y allows, N denies, Shift+N denies with a message.</p>
  {/if}
  <ul bind:this={list} id="approvals-list" hidden={queue.hidden && !inTask}>
    {#if !queue.hidden || inTask}
    {#each onScreen as group (group.key)}
      {@const first = group.requests[0] as PermissionRequest}
      {@const project = projects.get(first.project)}
      {@const facts = shared(group.requests)}
      {@const headId = `approval-group-${first.id}`}
      <!-- In its own task the header above says who, the sandbox and the plan: said once, for screen readers here. -->
      {@const ownTask = inTask !== null && approvalPlace.task !== null && group.requests.every((r) => r.session === approvalPlace.task) && project !== undefined}
      <!-- What its header says that a person must not miss: said again on the card, which is in sight when it is answered. -->
      {@const risks = ownTask ? [...facts.warnings, ...facts.billed.filter((b) => b.key).map((b) => b.text)] : []}
      <li class="group">
        <!-- Who asks and what is shared, said once for the task: Allow needs it in sight too. -->
        <div class="who" class:quiet={ownTask} id={headId} {@attach !ownTask && watchAll(headSeen, group.requests.map((r) => r.id))}>
          <!-- One line: the task's name gives way (all of it in the tooltip), the facts do not. -->
          <p class="session" title={who(first, project)}>
            <span class="dot" aria-hidden="true"></span><span class="name">{who(first, project)}</span>
          </p>
          <p class="chips">
            {#each facts.warnings as warning (warning)}
              <span class="chip warn" data-testid="approval-unsandboxed" title={warning === "No sandbox" ? "It can reach anything you can" : "Sandboxed, but its network is open"}>{warning}</span>
            {/each}
            {#if first.project !== workspace.project?.id}
              <span class="chip warn" data-testid="approval-other-project">Not this window's project</span>
            {/if}
            {#if !project}
              <span class="chip danger" data-testid="approval-unknown-project">Unknown project: paths cannot be checked</span>
            {/if}
            {#if facts.sandboxed}<span class="fact">Sandboxed</span>{/if}
            {#each facts.billed as billed (billed.text)}
              <span class="fact" class:key={billed.key} data-testid="approval-billing" title="Billed to {billed.text}"
                >{billed.text}</span
              >
            {/each}
          </p>
        </div>
        <ul class="cards">
    {#each group.stacks as stack (stack[0]?.id)}
      {@const request = stack[0] as PermissionRequest}
      {@const summary = describeTool(request.tool, request.input, request.call)}
      {@const what = verbAndObject(summary)}
      {@const ready = armed(request.id)}
      {@const domId = `approval-${request.id}`}
      {@const folder = folderOf(request, project)}
      {@const scopes = pathScopes(request.input, folder.path)}
      {@const parts = cardBody(request.input, request.call, summary)}
      {@const named = scopes.find((s) => s.path === what.object)}
      {@const always = alwaysOf(request, scopes)}
      {@const gaps = gapsOf(request.session)}
      {@const role = sessions.roles.get(request.session)}
      <!-- A task of one worker is the task itself: its name ("agent") would only be noise. -->
      {@const workerName = role?.kind === "worker" && role.coordinator !== null ? role.name : null}
      {@const agentNote = request.title && !repeats(request.title, request, summary.action) ? request.title : null}
      <!-- The plan it is billed to: on the task's header under Details, so here under Details too. -->
      {@const billedNote = ownTask ? facts.billed.filter((b) => !b.key).map((b) => b.text).join(", ") : ""}
      <!-- The core offers "Always allow" only in a sandbox with limited network: say so where it is missing. -->
      {@const noAlways = !always && sandboxWarning(request.session) !== null}
      <!-- Offered without a sandbox only by the person's "Also without a sandbox": said beside it. -->
      {@const uncontained = always !== null && request.tool !== KEY_TOOL && sandboxWarning(request.session) !== null}
      {@const extra = gaps || role?.kind === "worker" || agentNote || request.call?.kind === "execute" || billedNote || noAlways}
      <!-- In its own task, who asks is the header above: the card in sight counts for it. -->
      <li {@attach ownTask && risks.length === 0 && watch(headSeen, request.id)}>
        <!-- A focusable group is how the keys reach one request (Y, N, arrows). -->
        <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
        <div
          class="card"
          role="group"
          tabindex="0"
          data-request={request.id}
          aria-labelledby="{domId}-action"
          aria-describedby="{headId} {domId}-session approvals-keys"
          onkeydown={(event) => onKeydown(event, request)}
          onfocusin={() => {
            queue.focused = request.id;
            expand(request.id);
          }}
          onfocusout={(event) => {
            const to = event.relatedTarget;
            if (!(to instanceof Node && event.currentTarget.contains(to)) && queue.focused === request.id)
              queue.focused = null;
          }}
          onfocus={() => {
            keysOn = request.id;
            if (said?.text.endsWith(TYPED_END)) said = null;
          }}
          onblur={() => {
            if (keysOn === request.id) keysOn = null;
          }}
        >
          <p class="worker" id="{domId}-session">
            {#if workerName}{workerName}{/if}{#if stack.length > 1}<span data-testid="approval-stack"
                >{workerName ? " · " : ""}{stack.length} identical requests, answered one at a time</span
              >{/if}
          </p>
          <!-- A path inside the folder by its relative name; the scope line says which folder. -->
          <div class="title">
          <h3 id="{domId}-action" {@attach parts.length === 0 && watch(seen, request.id)}>
            {what.verb}{#if what.object}{" "}<code class="object" title={named?.path}
                >{named?.scope === "inside" ? named.relative : what.object}</code
              >{/if}
          </h3>
          {#if risks.length > 0}
            <!-- Screen readers hear these with who asks (aria-describedby). -->
            <p class="chips" aria-hidden="true" data-testid="approval-risks" {@attach watch(headSeen, request.id)}>
              {#each risks as risk (risk)}<span class="chip warn">{risk}</span>{/each}
            </p>
          {/if}
          </div>
          {#each scopes as scope}
            <!-- The path the title names is not said again. -->
            {@const path = scope === named ? "" : `: ${scope.scope === "inside" ? scope.relative : scope.path}`}
            {#if scope.scope === "inside"}
              <p class="line" data-testid="approval-scope" title={scope.path}>In {folder.name}{path}</p>
            {:else}
              <p class="chip danger" data-testid="approval-scope">
                {scope.scope === "outside" ? "Outside" : "Cannot tell if in"}{" "}{folder.name}{path}
              </p>
            {/if}
          {/each}
          {#if request.reason}
            <p class="line" data-testid="approval-reason">{request.reason.text}</p>
          {/if}
          {#if isOpen(request.id) && parts.length > 0}
            <div class="details" data-details {@attach watch(seen, request.id)}>
              {#each parts as part}
                {#if part.kind === "note"}
                  <p class="note">{part.text}</p>
                {:else if part.kind === "code"}
                  <pre class="code">{part.text}</pre>
                {:else if part.kind === "diff"}
                  <div class="diff" data-testid="approval-diff">
                    {#each part.removed as line}<del>{line}</del>{/each}{#each part.added as line}<ins>{line}</ins>{/each}
                  </div>
                {:else}
                  <dl>
                    {#each part.fields as field}
                      <dt>{field.label}</dt>
                      <dd><pre>{field.text}</pre></dd>
                    {/each}
                  </dl>
                {/if}
              {/each}
            </div>
          {:else if parts.length > 0}
            <button type="button" class="btn quiet sm more" data-testid="approval-details" onclick={() => expand(request.id)}
              >Show details</button
            >
          {/if}
          {#if extra}
            <!-- Context, not the request itself: one click away, its toggle on the answers' row. -->
            <div class="extra" id="{domId}-extra" hidden={!extraOpen.has(request.id)} data-testid="approval-extra-text">
              {#if gaps}<p>{gaps}</p>{/if}
              {#if role?.kind === "worker"}<p data-testid="approval-worker-copy">{workerCopy(request.session)}</p>{/if}
              {#if request.call?.kind === "execute"}<p>Paths in commands are not checked.</p>{/if}
              {#if agentNote}<p>Agent's note: {agentNote}</p>{/if}
              {#if billedNote}<p data-testid="approval-billed-note">Billed to {billedNote}</p>{/if}
              {#if noAlways}<p data-testid="approval-no-always">{NO_ALWAYS_NOTE}</p>{/if}
            </div>
          {/if}
          <!-- The answers stay in sight: a tall request scrolls under them, as under who asks. -->
          <div class="foot">
          <div class="row">
          <div class="after">
            {#if extra}
              <button
                type="button"
                class="btn quiet sm toggle-extra"
                aria-expanded={extraOpen.has(request.id)}
                aria-controls="{domId}-extra"
                data-testid={gaps ? "approval-sandbox-gaps" : "approval-extra"}
                onclick={() => (extraOpen.has(request.id) ? extraOpen.delete(request.id) : extraOpen.add(request.id))}
                >{@render icon("m9 6 6 6-6 6")}{gaps ? "Sandbox has gaps" : "Details"}</button
              >
            {/if}
            <button type="button" class="btn quiet sm" aria-keyshortcuts="Shift+N" onclick={() => openDeny(request)}
              >Deny and explain…</button
            >
            {#if always}
              <!-- Writes a rule (Settings > Rules): the same wait and checks as Allow, no key of its own. -->
              <button
                type="button"
                class="btn quiet sm always"
                aria-disabled={!allowable(request.id)}
                aria-describedby={uncontained || request.call?.kind === "execute" || request.tool === KEY_TOOL
                  ? `approval-always-note-${request.id}`
                  : undefined}
                data-testid="approval-always"
                onclick={(event) => answerByClick(event, request, "allow", true)}
                >{#if request.tool === PUSH_TOOL && pushScope(always)}{@const scope = pushScope(always)}Always allow pushes to <code
                    >{scope?.branches}</code
                  > on {scope?.remote}{:else if request.tool === KEY_TOOL}Always allow{:else if request.always?.tool === READ_FOLDER}Always allow reading <code>{always}</code>{:else}Always allow <code>{always}</code> here{/if}</button
              >
            {/if}
          </div>
          <div class="actions">
            <!-- The keys beside the buttons, not in them: a cap kept out of sight
                 inside a button left a blank on its right. -->
            <span class="keys" class:off={keysOn !== request.id} aria-hidden="true"
              ><kbd>N</kbd> deny · <kbd>Y</kbd> allow</span
            >
            <!-- Deny first, Allow trailing: the macOS order. Return never allows. -->
            <button
              type="button"
              class="btn deny"
              aria-disabled={!ready}
              aria-keyshortcuts="N"
              onclick={(event) => answerByClick(event, request, "deny")}>Deny</button
            >
            <button
              type="button"
              class="btn primary allow"
              aria-disabled={!allowable(request.id)}
              aria-keyshortcuts="Y"
              onclick={(event) => answerByClick(event, request, "allow")}
              >{request.tool === KEY_TOOL ? "Allow for this task" : "Allow"}{#if !ready}{#key armedAt(request.id)}<span
                    class="fill"
                    aria-hidden="true"
                    data-testid="approval-arming"
                    style:animation-duration="{Math.max(0, armedAt(request.id) - now)}ms"
                  ></span>{/key}{/if}</button
            >
          </div>
          </div>
          {#if uncontained}
            <p class="always-note" id={`approval-always-note-${request.id}`} data-testid="approval-always-note">{ALWAYS_UNCONTAINED_NOTE}</p>
          {:else if always && request.tool === KEY_TOOL}
            <p class="always-note" id={`approval-always-note-${request.id}`} data-testid="approval-always-note">{ALWAYS_KEY_NOTE}</p>
          {:else if always && request.call?.kind === "execute"}
            <!-- The command is exact, but what it runs is not: npm test runs package.json's scripts. -->
            <p class="always-note" id={`approval-always-note-${request.id}`} data-testid="approval-always-note">{ALWAYS_BASH_NOTE}</p>
          {/if}
          <!-- Why a press did not answer: the fill says "not yet" on screen, this says it to screen readers. -->
          <p class="wait" class:sr-only={said?.text === EARLY} aria-live="polite" data-testid="approval-wait"
            >{said?.id === request.id && (said.text !== EARLY || !ready) ? said.text : ""}</p
          >
          </div>
          {#if denying === request.id}
            <form
              onsubmit={(event) => {
                event.preventDefault();
                void answer(request, "deny", note.trim() || undefined);
              }}
            >
              <label for="{domId}-note">Message to the agent</label>
              <textarea id="{domId}-note" rows="2" bind:value={note}></textarea>
              <div class="actions">
                <span class="keys" aria-hidden="true">Enter sends · Shift+Enter: new line</span>
                <button type="button" class="btn quiet" onclick={closeDeny}>Cancel</button>
                <button type="submit" class="btn deny" aria-disabled={!ready} aria-keyshortcuts="Enter"
                  >Send denial</button
                >
              </div>
            </form>
          {/if}
        </div>
      </li>
    {/each}
        </ul>
      </li>
    {/each}
    {#if more > 0}
      <!-- The rest wait their turn on one line; nothing behind it can be answered unseen. -->
      <li>
        <button
          type="button"
          class="btn quiet sm more-line"
          data-testid="approvals-more"
          onclick={async () => {
            // The button goes away: focus moves on to the first card it showed, whole under the head.
            const before = cards().length;
            await showMore();
            const first = cards()[before];
            if (first) await bringUp(first);
          }}>{more} more {more === 1 ? "request" : "requests"}</button
        >
      </li>
    {/if}
    {/if}
  </ul>
  {#if inTask && otherTasks > 0}
    <!-- Other tasks' requests wait in their own conversations: one line opens the oldest.
         No number: the title bar's "N needs you" is the one count. -->
    <button
      type="button"
      class="btn quiet sm elsewhere"
      data-testid="approvals-elsewhere"
      onclick={() => {
        const oldest = elsewhere[0];
        if (oldest) void goTo(oldest);
      }}>{otherTasks === 1 ? "Another task needs you" : "Other tasks need you"}</button
    >
  {/if}
  {#if compact && otherTasks > 0}
    <!-- No task open: one line, not the cards, so the list beside does not move. -->
    <p class="waiting" data-testid="approvals-waiting">
      <span class="dot" aria-hidden="true"></span><span id="approvals-waiting-count"
        >{otherTasks === 1 ? "1 task needs you" : `${otherTasks} tasks need you`}</span
      ><span aria-hidden="true">{" · "}</span><button
        type="button"
        class="btn quiet sm"
        aria-describedby="approvals-waiting-count"
        onclick={() => void openOldest()}>Open</button
      >
    </p>
  {/if}
  </div>
</section>

<style>
  .approvals {
    /* At most about half the column: the agents stay in sight. */
    flex: 0 1 auto;
    max-height: 40%;
    min-height: 0;
    display: flex;
    flex-direction: column;
    padding: var(--sp-3) var(--sp-3);
  }
  /* While something waits, it keeps room for a request even in a short
     column (the stacked layout): a 26 px strip shows only who asks. */
  .approvals:not(.idle) {
    min-height: min(100%, 220px);
  }
  /* In the task's conversation, under what the agent said: the card is the
     heading, and the conversation keeps most of the room. */
  .approvals.in-task {
    max-height: 70%;
    padding: var(--sp-1) var(--sp-3) var(--sp-2);
  }
  .approvals.in-task:not(.idle) {
    min-height: 0;
  }
  .approvals.in-task.has-cards {
    min-height: min(100%, 140px);
  }
  /* Beside the new-task box: one line above it, never more. */
  .approvals.compact {
    max-height: none;
    padding: 0 0 var(--sp-3);
  }
  .approvals.compact:not(.idle) {
    min-height: 0;
  }
  .waiting {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
  .in-task .head:not(:focus-within),
  .compact .head:not(:focus-within) {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .elsewhere {
    align-self: flex-start;
    margin-top: var(--sp-2);
  }
  /* Hidden by the person: only the heading line, the room goes back to the agents. */
  .approvals.collapsed {
    min-height: 0;
  }
  .collapsed .head {
    margin-bottom: 0;
  }
  /* A request the keyboard reached is the one thing to decide: the rest of
     the window dims. Not after a click, where it would look like a modal. */
  .approvals.keyed:not(.idle):has(.card:focus-within) {
    position: relative;
    z-index: 5;
  }
  .approvals.keyed:not(.idle):has(.card:focus-within)::before {
    content: "";
    position: fixed;
    inset: 0;
    z-index: -1;
    background: var(--scrim);
  }
  .body {
    flex: 0 1 auto;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .approvals.idle {
    position: relative;
    padding: 0;
  }
  .idle .body {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    z-index: 1;
    padding: var(--sp-3) var(--sp-3);
    background: var(--s4);
    box-shadow: var(--card-shadow);
  }
  /* Visually hidden, like .visually-hidden elsewhere. */
  .idle:not(:focus-within) .body,
  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    padding: 0;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--sp-2);
    margin: 0 0 var(--sp-2);
  }
  h2 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
  }
  .count {
    color: var(--warn);
    font-weight: 500;
  }
  /* A 24 px target that does not make the heading row (and so the column
     above the request) taller: the request's details stay in sight. */
  .toggle {
    margin-block: calc(-1 * var(--sp-1));
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    min-height: 0;
    overflow: auto;
  }
  /* Flat, with a hairline: a floating shadow would be cut square by the
     list's scrolling edge. */
  .card {
    padding: var(--sp-3) var(--sp-4);
    border-radius: var(--r-lg);
    /* Tinted and outlined in the warning colour, so it stands out from the
       transcript around it in both themes; flat, as a shadow gets clipped. */
    --card-fill: linear-gradient(var(--warn-soft), var(--warn-soft)), var(--s2);
    background: var(--card-fill);
    /* A warning bar on the leading edge marks what waits for a decision. */
    box-shadow:
      inset 3px 0 0 var(--warn),
      0 0 0 1px color-mix(in srgb, var(--warn) 45%, transparent);
    /* Its top shows below the group head that sticks over the list. */
    scroll-margin-top: 56px;
  }
  /* The card the keys act on, however focus got there (the shortcut has
     modifiers, so browsers do not count it as keyboard focus). Inside: the
     list's scrolling would clip a ring outside the card. */
  .card:focus-within {
    box-shadow:
      inset 3px 0 0 var(--warn),
      inset 0 0 0 2px var(--accent),
      0 0 0 1px var(--separator);
  }
  .card:focus-visible {
    outline: none;
  }
  /* Who asks stays in sight while a tall request scrolls under it. */
  .who {
    position: sticky;
    top: 0;
    /* Above the cards' own sticky answers, which scroll under it. */
    z-index: 2;
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    padding-bottom: 2px;
    background: var(--s1);
  }
  /* In its own task the header says all of it: kept for screen readers only. */
  .who.quiet {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .session {
    flex: 1 1 0;
    min-width: 4em;
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    margin: 0;
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
  .name {
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--warn);
  }
  /* The request, and beside it what its task's header warns of. */
  .title {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--sp-1) var(--sp-2);
  }
  h3 {
    margin: 0 0 2px;
    font-size: 16px;
    font-weight: 600;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }
  p {
    margin: 0;
  }
  .line,
  .empty,
  .notice:not(:empty) {
    margin: 0 0 var(--sp-1);
    color: var(--text-2);
    font-size: var(--fs-ui);
    overflow-wrap: anywhere;
  }
  .notice:not(:empty) {
    color: var(--warn);
  }

  /* Risk chips: what reaches past the sandbox or the project. */
  /* Never cut: in a narrow column they wrap beside the name. */
  .chips {
    flex: 0 1 auto;
    min-width: 0;
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    align-items: center;
    gap: var(--sp-1) var(--sp-2);
    margin: 0;
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .chips:empty {
    display: none;
  }
  .chip {
    display: block;
    width: fit-content;
    max-width: 100%;
    margin: var(--sp-1) 0 2px;
    padding: 2px var(--sp-2);
    border-radius: var(--r-control);
    font-size: var(--fs-ui);
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .chips .chip {
    margin: 0;
  }
  .chip.warn {
    background: var(--warn-soft);
    color: var(--warn);
  }
  .chip.danger {
    background: var(--danger-soft);
    color: var(--danger);
  }
  .fact.key {
    color: var(--warn);
  }
  .group {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  .cards {
    gap: var(--sp-2);
    overflow: visible;
  }
  .worker:empty {
    display: none;
  }
  .worker {
    margin: 0 0 var(--sp-1);
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .object {
    padding: 1px var(--sp-2);
    font: 500 14px / 1.4 var(--mono);
    background: var(--s3);
    border-radius: var(--radius-xs);
  }
  .details {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    margin: var(--sp-1) 0 0;
    /* Scrolled to whole: fractional heights would leave a sliver clipped. */
    scroll-margin: var(--sp-1);
  }
  .note {
    font-size: var(--fs-ui);
    overflow-wrap: anywhere;
  }
  .code,
  .diff,
  dl {
    padding: var(--sp-2) var(--sp-3);
    border-radius: var(--r-sm);
    background: var(--s1);
  }
  /* Label and value side by side: the buttons stay in sight in a short column. */
  dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: baseline;
    gap: var(--sp-1) var(--sp-3);
    margin: 0;
  }
  /* Taken out and put in, one line each, as the review diff marks them. */
  .diff {
    max-height: 160px;
    overflow: auto;
    padding-inline: 0;
    font: 13px / 1.45 var(--mono);
  }
  del,
  ins {
    display: block;
    padding: 0 var(--sp-3) 0 var(--sp-2);
    border-left: 3px solid;
    text-decoration: none;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  del {
    background: var(--danger-soft);
    border-left-color: var(--danger);
  }
  ins {
    background: var(--ok-soft);
    border-left-color: var(--ok);
  }
  del::before,
  ins::before {
    content: "- ";
    color: var(--text-2);
  }
  ins::before {
    content: "+ ";
  }
  dt {
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
  dd {
    margin: 0;
  }
  pre {
    margin: 0;
    max-height: 160px;
    overflow: auto;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-size: var(--fs-ui);
  }
  /* Muted: every Linux card has gaps, and the warning colour on every card
     would teach people to skip the real warnings. */
  .extra {
    margin: var(--sp-1) 0 0;
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
  .extra p + p {
    margin-top: var(--sp-1);
  }
  .toggle-extra {
    gap: var(--sp-1);
  }
  .toggle-extra[aria-expanded="true"] .icon {
    transform: rotate(90deg);
  }
  .foot {
    position: sticky;
    bottom: 0;
    z-index: 1;
    margin-inline: calc(-1 * var(--sp-1));
    padding: var(--sp-2) var(--sp-1) 0;
    /* Opaque, as a tall request scrolls under it: the card's own fill. */
    background: var(--card-fill, var(--s2));
  }
  /* One row: the quiet answers on the left, Deny and Allow trailing; a
     narrow card puts the answers on a line of their own. */
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-2) var(--sp-2);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: var(--sp-2);
    margin-left: auto;
  }
  .after {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-1) var(--sp-2);
    min-width: 0;
  }
  .after .quiet:first-child {
    margin-left: calc(-1 * var(--sp-2));
  }
  .always code {
    font: 12px / 1.3 var(--mono);
  }
  .wait:empty {
    display: none;
  }
  .always-note {
    margin-top: var(--sp-1);
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
  .wait {
    margin-top: var(--sp-1);
    color: var(--warn);
    font-size: var(--fs-ui);
    /* Scrolled to whole: fractional heights would leave a sliver clipped. */
    scroll-margin: var(--sp-1);
  }
  .allow {
    position: relative;
    overflow: hidden;
  }
  /* The wait before Allow counts, as a 2 px fill along the button's foot. */
  .fill {
    position: absolute;
    left: 0;
    bottom: 0;
    height: 2px;
    width: 100%;
    background: currentColor;
    transform-origin: left;
    animation-name: arm;
    animation-timing-function: linear;
    animation-fill-mode: both;
  }
  @keyframes arm {
    from {
      transform: scaleX(0);
    }
    to {
      transform: scaleX(1);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .fill {
      animation: none;
      transform: scaleX(0.5);
    }
  }
  .more {
    margin-top: var(--sp-2);
  }
  .more-line {
    margin-left: calc(-1 * var(--sp-2));
  }
  /* The keys answer only on the card itself; elsewhere they would type
     into a field. Out of sight, not out of the layout: the buttons never
     move under the pointer when the caps come and go. */
  .keys {
    color: var(--text-2);
    font-size: var(--fs-ui-sm);
    white-space: nowrap;
  }
  .keys.off {
    visibility: hidden;
  }
  kbd {
    padding: 1px var(--sp-1);
    border-radius: 5px;
    background: color-mix(in srgb, currentColor 14%, transparent);
    font: 500 12px / 1.3 var(--font);
  }
  form {
    margin-top: var(--sp-2);
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  label {
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
  textarea {
    font: inherit;
    color: inherit;
    padding: var(--sp-2) var(--sp-2);
    background: var(--s3);
    border: 0;
    border-radius: var(--radius);
  }
  .icon {
    flex: none;
    width: 15px;
    height: 15px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .error {
    color: var(--danger);
    margin: 0 0 var(--sp-2);
  }
  @media (forced-colors: active) {
    .card,
    .chip {
      border: 1px solid CanvasText;
    }
    .card:focus-within {
      outline: 2px solid Highlight;
      outline-offset: -3px;
    }
    button {
      border: 1px solid ButtonText;
    }
    button[aria-disabled="true"] {
      color: GrayText;
    }
  }
</style>
