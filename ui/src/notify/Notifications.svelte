<script lang="ts">
// Toasts for agent events, announced through live regions without taking
// focus. Requests for approval and errors are announced at once, the rest
// politely. The approvals toast steps aside while an approval card is on
// screen (a new request is then said politely, by itself, for screen
// readers); while a modal covers the window, a banner over it says that
// approvals wait, so a request is never hidden. While the list is in sight
// it says what waits, what is done and what to review: a toast about tasks
// whose rows are in sight, or that are open, is only said, and a system
// notification still comes while Ovra is behind. One toast shows at a time,
// in up to two lines, with "+N" for the rest. The visible toast is not a live
// region: what it says is read without its buttons, and never about the
// task open in the centre, whose own lines say it.
import { tick, untrack } from "svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { ARM_MS, approvalQueue } from "../approvals/queue.svelte";
import { taskBoards } from "../board/boards.svelte";
import { sessionBrowsers } from "../browser/browser.svelte";
import { awayWatch } from "../coordinator/away.svelte";
import { registerCommand } from "../keys/commands";
import { announce, spoke } from "../kit/announce.svelte";
import type { PermissionId, SessionId } from "../lib/protocol";
import { liveNeeds } from "../needs/live.svelte";
import { intoProjectOf } from "../needs/project";
import { toolKey, waitingTasks } from "../needs/queue";
import { showNeed } from "../needs/walk.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { APPROVALS_KEY, watchAgents } from "./agent-events";
import { type NeedNotice, type NoticeAnswers, needNotices } from "./need-notices";
import { Notifier, overlaps, type Toast } from "./notifier.svelte";
import {
  type NoticeAnswer,
  notifyPrefs,
  refreshPermission,
  type SystemNotifications,
  systemNotifications,
} from "./system.svelte";

/** What a task's row says too: requests, done tasks and sessions, changes to review. Not errors. */
function rowSays(toast: Toast): boolean {
  if (toast.key === APPROVALS_KEY) return true;
  return toast.level !== "error" && (toast.key?.startsWith("task:") || toast.key?.startsWith("session:")) === true;
}

/** The most pressing first, then the newest: the one toast in sight. */
function rank(a: Toast, b: Toast): number {
  const weight = { error: 0, attention: 1, info: 2 };
  return weight[a.level] - weight[b.level] || b.id - a.id;
}

/** A notification opens its task, and the title counts the Needs you list. */
let { system }: { system?: SystemNotifications } = $props();

const { transport, workspace } = useOvra();
// svelte-ignore state_referenced_locally
const needs = liveNeeds(transport);
// svelte-ignore state_referenced_locally
const sessions = agentSessions(transport);
// svelte-ignore state_referenced_locally
const notifier = new Notifier(system ?? systemNotifications(transport));

/** Focuses the request the notification is about, not just the first one. */
function review(id: PermissionId): void {
  const need = needs.list.find((n) => n.key === toolKey(id));
  if (need) void showNeed(transport, workspace, need);
}

async function openReview(lead: SessionId): Promise<void> {
  await intoProjectOf(transport, workspace, lead, () =>
    workspace.openSheet({ kind: "task", session: lead, tab: "review" }),
  );
}

$effect(() => watchAgents(transport, notifier, review, openReview));

/**
 * System notifications for what holds a task up, one per task, only for
 * entries that came while Ovra was behind: what came while it was in front
 * was seen. The first time something needs the person, Ovra asks for the
 * permission where the system asks by itself.
 */
const told = new Set<string>();
/** The tags shown, with what each said. */
const sent = new Map<string, string>();
let askedOnce = false;
/** Said once ever: the system blocks Ovra's notifications, with one press to its settings. */
const BLOCKED_SAID = "ovra.notify.blocked-said";

function sayBlocked(system: SystemNotifications): void {
  try {
    if (localStorage.getItem(BLOCKED_SAID)) return;
    localStorage.setItem(BLOCKED_SAID, "1");
  } catch {
    return;
  }
  notifier.notify(
    {
      key: "system-permission",
      level: "attention",
      text: "The system blocks Ovra's notifications.",
      action: { label: "Allow", run: () => system.openSettings?.() },
    },
    "Ovra",
    false,
  );
}

// svelte-ignore state_referenced_locally
const boards = taskBoards(transport);
// svelte-ignore state_referenced_locally
const browsers = sessionBrowsers(transport);

/**
 * A press on a notification's button or its Reply, as on the card: a
 * request is never answered within `ARM_MS` of its arrival; a failed answer
 * opens what it was about.
 */
function answerFromNotice(notice: NeedNotice, ask: NoticeAnswers, answer: NoticeAnswer): void {
  const show = () => void showNeed(transport, workspace, notice.first);
  if (ask.what === "question") {
    const text = "text" in answer ? answer.text : ask.options[answer.button];
    if (text) void boards.answer(ask.task, ask.entry.id, text).catch(show);
    return;
  }
  if (!("button" in answer)) return;
  const button = ask.buttons[answer.button];
  if (button === undefined) return;
  const allow = button.destructive !== true;
  if (ask.what === "site") {
    void browsers.answer(ask.site, allow).catch(show);
    return;
  }
  const arrived = approvals.arrived.get(ask.request.id);
  if (arrived === undefined || Date.now() - arrived < ARM_MS) return;
  void approvals.answer(ask.request.id, allow ? "allow" : "deny");
}

function send(notice: NeedNotice): void {
  const ask = notice.ask;
  sent.set(notice.tag, `${notice.body}\n${ask?.id ?? ""}`);
  // Named only when told: the list changes far more often than a notification is sent.
  notifier.system.show(
    sessions.name(notice.lead),
    notice.body,
    notice.tag,
    () => void showNeed(transport, workspace, notice.first),
    {
      thread: notice.lead,
      ...(ask
        ? {
            ask: {
              id: ask.id,
              buttons: ask.buttons,
              reply: ask.reply,
              answer: (answer: NoticeAnswer) => answerFromNotice(notice, ask, answer),
            },
          }
        : {}),
    },
  );
}

function tell(notices: NeedNotice[]): void {
  const system = notifier.system;
  const live = new Set(notices.map((n) => n.tag));
  for (const tag of [...sent.keys()]) {
    if (live.has(tag)) continue;
    system.close(tag);
    sent.delete(tag);
  }
  const fresh = notices.filter((n) => n.keys.some((key) => !told.has(key)));
  told.clear();
  for (const notice of notices) for (const key of notice.keys) told.add(key);
  // Told before and changed since (one of two answered): said again, as it is now.
  const changed = notices.filter(
    (n) => !fresh.includes(n) && sent.has(n.tag) && sent.get(n.tag) !== `${n.body}\n${n.ask?.id ?? ""}`,
  );
  if (fresh.length === 0 && changed.length === 0) return;
  if (fresh.length > 0 && system.asksItself && system.permission() === "default" && notifyPrefs.system && !askedOnce) {
    askedOnce = true;
    void system.request().then((answer) => {
      if (answer === "granted" && !system.inForeground()) for (const notice of fresh) send(notice);
    });
    return;
  }
  if (system.permission() !== "granted") {
    if (fresh.length > 0 && system.permission() === "denied" && system.openSettings && notifyPrefs.system)
      sayBlocked(system);
    return;
  }
  // In front, a changed one is only taken back: no banner over Ovra.
  if (system.inForeground()) {
    for (const notice of changed) {
      system.close(notice.tag);
      sent.delete(notice.tag);
    }
    return;
  }
  for (const notice of [...changed, ...fresh]) send(notice);
}

$effect(() => {
  const notices = needNotices(needs.list);
  untrack(() => tell(notices));
});

// Back in front: the person may have changed the permission in the system's settings.
$effect(() => {
  const again = () => void refreshPermission(transport);
  window.addEventListener("focus", again);
  return () => window.removeEventListener("focus", again);
});

// Seen from another tab or window too: "(2) Ovra" while two things wait in the Needs you list.
const approvals = approvalQueue(transport);
$effect(() => {
  const waiting = waitingTasks(needs.list);
  const base = document.title.replace(/^\(\d+\) /, "");
  document.title = waiting > 0 ? `(${waiting}) ${base}` : base;
  return () => {
    document.title = base;
  };
});

$effect(() =>
  registerCommand({
    id: "notify.enable_system",
    title: "Turn on system notifications",
    run: async () => {
      notifyPrefs.system = true;
      const answer = await notifier.system.request();
      const text = {
        granted: "System notifications on: Ovra tells you when an agent needs you.",
        denied: "System notifications blocked. Allow them in system settings.",
        default: "System notifications stay off.",
        unsupported: "System notifications are not available here.",
      }[answer];
      notifier.notify({ key: "system-permission", level: answer === "granted" ? "info" : "error", text });
    },
  }),
);

/** Bumped when what is on screen may have changed (focus moved, as it does when a modal opens or closes; a resize), so the checks below run again. */
let looked = $state(0);
// Untracked: focus events fire inside other components' effects (a dialog focusing its field), which must not come to depend on this.
const look = () => untrack(() => looked++);

/** An approval card (or the line to other tasks' cards) is in sight: no toast for approvals then, and no banner. */
function cardInSight(): boolean {
  void looked;
  // Hidden by the person: said at once, without waiting for the next focus change.
  // (In a task Hide does not apply: its cards show.)
  if (approvals.hidden && !document.querySelector("[data-testid=approvals][data-task]")) return false;
  // A task's conversation shows its own cards only: other tasks' requests get the
  // toast unless its "Other tasks need you" line, which goes to them, is in sight.
  if (document.querySelector("[data-testid=approvals][data-elsewhere]")) {
    const line = document.querySelector<HTMLElement>("[data-testid=approvals-elsewhere]");
    return line !== null && inSight(line);
  }
  // The board's approval boxes too: in a task's footer and in the Needs you list,
  // and the Needs you menu's rows with Deny and Allow.
  for (const card of document.querySelectorAll<HTMLElement>(
    "[data-testid=approvals] [data-request], [data-testid=approval-box], [data-testid=needs-row][data-asks]",
  )) {
    if (inSight(card)) return true;
  }
  return false;
}

function inSight(element: HTMLElement): boolean {
  const box = element.getBoundingClientRect();
  return box.bottom > 0 && box.top < window.innerHeight && box.height > 0 && !element.closest("[hidden]");
}

/** The open modal, if any: it covers the approvals. */
function modal(): HTMLElement | null {
  void looked;
  return document.querySelector<HTMLElement>("[role=dialog][aria-modal=true], dialog[open][aria-modal=true]");
}

/** The task whose row is `lead` is open in the centre: itself, or one of its parts. */
function open(lead: string): boolean {
  const selected = workspace.selected;
  if (selected === lead) return true;
  const role = selected === "coordinator" ? undefined : sessions.roles.get(selected);
  return role?.kind === "worker" && role.coordinator === lead;
}

/** The task's row is on screen, not under something. */
function rowInSight(lead: string): boolean {
  const row = document.querySelector<HTMLElement>(`[data-row="${CSS.escape(lead)}"]`);
  return row !== null && row.closest("[inert]") === null && inSight(row);
}

/** A failure the "While you were away" line says already, with why and the next step (round 13, 3A). */
function awaySays(toast: Toast): boolean {
  const about = toast.about ?? [];
  return toast.level === "error" && about.length > 0 && about.every((lead) => awayWatch.saysFailed(lead));
}

/** Every task the toast is about can be seen: open, or its row in sight. */
function seen(toast: Toast): boolean {
  void looked;
  const about = toast.about ?? [];
  return about.length > 0 && about.every((lead) => open(lead) || rowInSight(lead));
}

const covered = $derived(approvals.pending.length > 0 && modal() !== null);
/** Requests still to answer: one just answered gets no toast while its card goes, before the core says it is resolved. */
const unanswered = $derived(approvals.pending.some((r) => !approvals.answering.has(r.id)));
const shown = $derived(
  notifier.toasts
    .filter(
      (t) =>
        !(rowSays(t) && seen(t)) &&
        !awaySays(t) &&
        (t.key !== APPROVALS_KEY || (unanswered && approvals.focused === null && !covered && !cardInSight())),
    )
    .sort(rank),
);

/**
 * Said once each, politely, whether shown or not: a task's news that is not
 * about the task open in the centre (its own lines say it). Requests are
 * said by the assertive region or `said`; errors by the assertive region.
 */
const heard = new Set<number>();
$effect(() => {
  for (const toast of notifier.toasts) {
    if (heard.has(toast.id) || toast.key === APPROVALS_KEY || toast.level === "error") continue;
    heard.add(toast.id);
    // A request for the person (setup failed) whose toast shows is said by the urgent region; one beside its row, here.
    if (toast.level !== "info" && untrack(() => !(rowSays(toast) && seen(toast)))) continue;
    if (!(toast.about ?? []).some((lead) => untrack(() => open(lead)))) announce(toast.text);
  }
});

/**
 * A new request while its toast steps aside (a card in sight, focus on one, a
 * modal's banner): said politely by itself, once, so a screen reader hears what
 * is asked and not only the task's "Needs you". Where the toast shows, it says it.
 */
let said = $state<{ id: string; text: string } | null>(null);
$effect(() => {
  const asked = notifier.asked;
  untrack(() => {
    said = asked && !shown.some((t) => t.key === APPROVALS_KEY) ? asked : null;
  });
});
// Answered (or answering): no longer said.
$effect(() => {
  const id = said?.id;
  if (id !== undefined && !approvals.pending.some((r) => r.id === id && !approvals.answering.has(r.id))) said = null;
});

/** Closes the modal (as Escape would) and shows the oldest request. */
function showApprovals(): void {
  modal()?.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape", key: "Escape", bubbles: true }));
  const first = approvals.pending[0];
  if (first) setTimeout(() => review(first.id));
}
/** Requests and errors in sight are said at once, without the toast's buttons. */
const urgent = $derived(shown.filter((t) => t.level !== "info"));
// What these regions say counts as said: the Needs you count then does not say it again.
const spokenIds = new Set<string>();
$effect(() => {
  const ids = [...urgent.map((t) => `t${t.id}`), ...(said ? [`r${said.id}`] : [])];
  untrack(() => {
    const fresh = ids.filter((id) => !spokenIds.has(id));
    for (const id of fresh) spokenIds.add(id);
    if (fresh.length > 0) spoke();
  });
});

/** The gaps under and over the stack, as in the styles. */
const BOTTOM = 32;
const TOP = 44;
/** The gap between the stack and what it sits next to. */
const GAP = 8;
let stack = $state<HTMLElement>();
/**
 * The stack moves to the top while, at the bottom, it would cover what has
 * focus (WCAG 2.4.11).
 */
let atTop = $state(false);

/**
 * The stack lies over the list, just above its foot: the decisions sit at
 * the bottom of the centre, and the box there is where the person types.
 * With the list made inert (under something), the stack goes to the top.
 */
let spot = $state<{ left: number; width: number; bottom: number; top: number; hidden: boolean } | null>(null);

function listSpot(): typeof spot {
  const column = document.querySelector<HTMLElement>("[data-toasts-over]");
  if (!column) return null;
  const box = column.getBoundingClientRect();
  const field = column.querySelector<HTMLElement>("[data-toasts-above]")?.getBoundingClientRect();
  const bar = document.querySelector<HTMLElement>("[data-testid=top-bar]")?.getBoundingClientRect();
  return {
    left: box.left,
    width: Math.min(380, box.width),
    bottom: window.innerHeight - (field?.top ?? box.bottom) + GAP,
    top: (bar?.bottom ?? TOP) + GAP,
    hidden: column.hasAttribute("inert"),
  };
}

function place(): void {
  const focus = document.activeElement;
  if (!stack) return;
  spot = listSpot();
  if (stack.contains(focus)) {
    // Focus on a toast: it stays where it is.
    return;
  }
  if (spot?.hidden) {
    atTop = true;
    return;
  }
  const box = stack.getBoundingClientRect();
  const bottom = window.innerHeight - (spot?.bottom ?? BOTTOM);
  const left = spot?.left ?? box.left;
  const right = spot ? spot.left + spot.width : box.right;
  const low = { left, right, top: bottom - box.height, bottom };
  // The focused control with its own row (a task box's Send, a card's Allow): the stack covers none of it.
  const around =
    focus instanceof HTMLElement && focus !== document.body ? (focus.closest("form, [role=group]") ?? focus) : null;
  const focused = around?.getBoundingClientRect() ?? null;
  atTop = !!focused && overlaps(low, focused);
}

// A card that comes on the page later than its request (a task opened after it
// asked, a box that waits for its transcript) puts the toast aside at once:
// looked at again whenever an approval box (or a Needs you row that answers) comes or goes, while the toast waits.
const asking = $derived(notifier.toasts.some((t) => t.key === APPROVALS_KEY));
$effect(() => {
  if (!asking || typeof MutationObserver === "undefined") return;
  const box = "[data-testid=approval-box], [data-testid=needs-row][data-asks]";
  const has = (nodes: NodeList) =>
    [...nodes].some((n) => n instanceof Element && (n.matches(box) || n.querySelector(box) !== null));
  const watch = new MutationObserver((records) => {
    if (records.some((r) => has(r.addedNodes) || has(r.removedNodes))) look();
  });
  watch.observe(document.body, { childList: true, subtree: true });
  return () => watch.disconnect();
});

// Shown again: look once the cards are back on the page.
$effect(() => {
  if (!approvals.hidden) void tick().then(look);
});

// A new request, or another task opened: its card may now be on the page, so no toast beside it.
$effect(() => {
  void approvals.pending.length;
  void workspace.selected;
  void tick().then(look);
});

// Again when the list's foot changes size and when the list goes under something.
$effect(() => {
  void workspace.project;
  void workspace.place.sheet;
  let gone = false;
  let resized: ResizeObserver | null = null;
  let hidden: MutationObserver | null = null;
  const again = () =>
    untrack(() => {
      place();
      look();
    });
  void tick().then(() => {
    if (gone) return;
    const column = document.querySelector("[data-toasts-over]");
    const field = column?.querySelector("[data-toasts-above]");
    // Not in every test DOM.
    if (field && typeof ResizeObserver !== "undefined") {
      resized = new ResizeObserver(again);
      resized.observe(field);
    }
    if (column) {
      hidden = new MutationObserver(again);
      hidden.observe(column, { attributes: true, attributeFilter: ["inert"] });
    }
    again();
  });
  return () => {
    gone = true;
    resized?.disconnect();
    hidden?.disconnect();
  };
});

// Again whenever the stack changes size, focus moves or the window resizes.
$effect(() => {
  void shown[0]?.id;
  untrack(place);
});

$effect(() => {
  // Untracked: focus events fire inside other components' effects (a panel
  // focusing itself), which must not come to depend on what place() reads.
  const again = () =>
    untrack(() => {
      place();
      look();
    });
  document.addEventListener("focusin", again);
  window.addEventListener("resize", again);
  return () => {
    document.removeEventListener("focusin", again);
    window.removeEventListener("resize", again);
  };
});
</script>

{#snippet toast(item: Toast, more: number)}
  {@const subject = item.subject && item.text.startsWith(item.subject) ? item.subject : ""}
  <!-- It stays while the pointer or the focus is on it: nothing to press, only a pause. -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="toast {item.level}"
    data-testid="toast"
    onpointerenter={() => notifier.hold(item.id)}
    onpointerleave={(e) => {
      if (!e.currentTarget.contains(document.activeElement)) notifier.release(item.id);
    }}
    onfocusin={() => notifier.hold(item.id)}
    onfocusout={(e) => {
      const to = e.relatedTarget;
      if (!(to instanceof Node && e.currentTarget.contains(to)) && !e.currentTarget.matches(":hover")) notifier.release(item.id);
    }}
  >
    <span class="dot" aria-hidden="true"></span>
    <p title={item.text} class:split={subject}>
      {#if subject}<b class="subject">{subject}</b>{/if}<span class="rest">{item.text.slice(subject.length)}</span>
    </p>
    {#if more > 0}<span class="more" title="{more} more">+{more}</span>{/if}
    {#if item.action}
      {@const action = item.action}
      <button
        type="button"
        class="act"
        onclick={() => {
          notifier.dismiss(item.id);
          action.run();
        }}>{action.label}</button
      >
    {/if}
    <button type="button" class="close" aria-label="Dismiss notification" onclick={() => notifier.dismiss(item.id)}
      ><Icon name="close" small /></button
    >
  </div>
{/snippet}

{#if covered}
  {@const count = approvals.pending.length}
  <div class="banner" role="status" data-testid="approvals-banner">
    <span class="dot" aria-hidden="true"></span>
    <!-- No number: the title bar's Needs you count is the only count (docs/glossary.md). -->
    <p>{count === 1 ? "An approval waits" : "Approvals wait"}</p>
    <button type="button" class="act" onclick={showApprovals}>Show</button>
  </div>
{/if}
<div
  class="notifications"
  class:top={atTop}
  data-testid="notifications"
  style:left={spot ? `${spot.left}px` : undefined}
  style:right={spot ? "auto" : undefined}
  style:width={spot ? `${spot.width}px` : undefined}
  style:bottom={spot && !atTop ? `${spot.bottom}px` : undefined}
  style:top={spot && atTop ? `${spot.top}px` : undefined}
  bind:this={stack}
>
  {#each shown.slice(0, 1) as item (item.id)}{@render toast(item, shown.length - 1)}{/each}
  <div class="visually-hidden" aria-live="assertive" data-testid="toasts-urgent">
    {#each urgent as item (item.id)}<p>{item.text}</p>{/each}
  </div>
  <div class="visually-hidden" aria-live="polite" data-testid="approvals-said">
    <!-- A new node per request: the same words for the next one are said again. -->
    {#if said}{#key said.id}<p>{said.text}</p>{/key}{/if}
  </div>
</div>

<style>
  .notifications {
    position: fixed;
    right: 352px;
    bottom: 32px;
    z-index: 10;
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    width: min(380px, calc(100vw - 32px));
    pointer-events: none;
  }
  /* Under the header, over the main area. */
  .notifications.top {
    top: 44px;
    bottom: auto;
  }
  /* Over any modal and its scrim: an approval is never hidden. Just under
     the title bar (36 px), so it never covers the title bar's search. */
  .banner {
    position: fixed;
    top: 42px;
    left: 50%;
    z-index: 1000;
    transform: translateX(-50%);
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    padding: var(--sp-2) var(--sp-1) var(--sp-2) var(--sp-3);
  }
  .banner .dot {
    background: var(--warn);
  }
  /* One look for every notice that floats over the window: toasts and the
     approvals banner share the surface, the corners, the insets and the dot. */
  .toast,
  .banner {
    color: var(--text);
    background: var(--s4);
    border-radius: var(--r-lg);
    box-shadow: var(--card-shadow);
  }
  .toast {
    pointer-events: auto;
    align-items: start;
    padding: var(--sp-2) var(--sp-1) var(--sp-2) var(--sp-3);
    animation: toast-in var(--dur-3) var(--ease-out);
  }
  @keyframes toast-in {
    from {
      opacity: 0;
      transform: translateY(var(--sp-2));
    }
  }
  .dot {
    --dot: 7px;
    flex: none;
    width: var(--dot);
    height: var(--dot);
    border-radius: 50%;
    background: var(--accent);
  }
  /* On the first line of the words, wherever they wrap to. */
  .toast .dot {
    margin-top: calc((1lh - var(--dot)) / 2);
  }
  .attention .dot {
    background: var(--warn);
  }
  .error .dot {
    background: var(--danger);
  }
  /* Up to two lines (three in a narrow list), cut at the end. The words take the room first: in a
     narrow list the action moves under them, and only Dismiss stays beside them. */
  .notifications {
    container: toasts / inline-size;
  }
  .toast {
    display: grid;
    gap: var(--sp-1) var(--sp-2);
    grid-template-areas: "dot text more act close";
    grid-template-columns: auto minmax(0, 1fr) auto auto auto;
  }
  @container toasts (width < 320px) {
    .toast {
      grid-template-areas:
        "dot text more close"
        ". act act act";
      grid-template-columns: auto minmax(0, 1fr) auto auto;
    }
    .toast p {
      -webkit-line-clamp: 3;
      line-clamp: 3;
    }
    .toast .act {
      justify-self: start;
      margin-left: calc(-1 * var(--sp-2));
    }
  }
  .dot {
    grid-area: dot;
  }
  .more {
    grid-area: more;
  }
  .act {
    grid-area: act;
  }
  .close {
    grid-area: close;
  }
  p {
    display: -webkit-box;
    grid-area: text;
    min-width: 0;
    margin: 0;
    overflow: hidden;
    overflow-wrap: anywhere;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }
  .subject {
    font-weight: 600;
  }
  /* With a task's name first: the name keeps one line and gives way, so what
     the task needs stays whole, wrapping to two lines (PHP-6). */
  p.split {
    display: flex;
    flex-direction: column;
  }
  .split .subject {
    display: -webkit-box;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }
  /* On a line of its own, what follows the name starts as a sentence does. */
  .split .rest::first-letter {
    text-transform: uppercase;
  }
  .split .rest {
    display: -webkit-box;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }
  .more {
    flex: none;
    color: var(--text-2);
    font: var(--t-small);
  }
  button {
    display: grid;
    place-items: center;
    min-width: var(--ctl-sm);
    height: var(--ctl-sm);
    font: inherit;
    padding: 0 var(--sp-2);
    color: var(--text-2);
    background: transparent;
    border: 0;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  button:hover {
    color: var(--text);
    background: var(--s3);
  }
  button.act {
    color: var(--accent);
    font-weight: 500;
  }
  /* Beside the first line, not in the middle of the words. */
  .toast button,
  .banner button {
    margin-block: calc((1lh - var(--ctl-sm)) / 2);
  }
  .close {
    padding: 0;
  }
  .notifications > .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  @media (max-width: 900px) {
    .notifications {
      right: 16px;
    }
  }
  @media (forced-colors: active) {
    .toast {
      border: 1px solid CanvasText;
    }
  }
</style>
