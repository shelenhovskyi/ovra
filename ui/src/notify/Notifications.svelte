<script lang="ts">
// Toasts for agent events, announced through live regions without taking
// focus. Requests for approval and errors are announced at once, the rest
// politely. The approvals toast steps aside while an approval card is on
// screen (a new request is then said politely, by itself, for screen
// readers); while a modal covers the window, a banner over it says that
// approvals wait, so a request is never hidden.
import { tick, untrack } from "svelte";
import { openReviews } from "../agents/sessions.svelte";
import { approvalQueue } from "../approvals/queue.svelte";
import { registerCommand } from "../keys/commands";
import type { PermissionId, SessionId } from "../lib/protocol";
import { liveNeeds } from "../needs/live.svelte";
import { toolKey } from "../needs/queue";
import { showNeed } from "../needs/walk.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { mainView } from "../shell/main-view.svelte";
import { APPROVALS_KEY, watchAgents } from "./agent-events";
import { Notifier, overlaps, type SystemNotifications, type Toast } from "./notifier.svelte";

let {
  system,
  board = false,
}: {
  system?: SystemNotifications;
  /** In the board's shell: a notification opens its task's sheet, and the title counts the Needs you list. */
  board?: boolean;
} = $props();

const { transport, workspace } = useOvra();
// svelte-ignore state_referenced_locally
const needs = board ? liveNeeds(transport) : null;
// svelte-ignore state_referenced_locally
const notifier = new Notifier(system);

/** Focuses the request the notification is about, not just the first one. */
function review(id: PermissionId): void {
  if (!needs) {
    approvals.reveal(id);
    return;
  }
  const need = needs.list.find((n) => n.key === toolKey(id));
  if (need) void showNeed(workspace, need);
}

function openReview(lead: SessionId, changed: SessionId[]): void {
  if (board) workspace.openSheet({ kind: "task", session: lead, tab: "review" });
  else openReviews(changed);
}

$effect(() => watchAgents(transport, notifier, review, openReview));

/** Reviews open, or on the board a task's Review tab: decisions sit at the bottom there. */
const reviewing = $derived(
  board
    ? workspace.place.sheet?.kind === "task" && workspace.place.sheet.tab === "review"
    : mainView.current === "reviews",
);

// Reviews open: its "to review" toasts would only cover the diff, and count down there.
$effect(() => {
  const open = reviewing;
  untrack(() => notifier.stepAsideForReviews(open));
});

// Seen from another tab or window too: "(2) Ovra" while two requests wait (on the board: the Needs you count).
const approvals = approvalQueue(transport);
$effect(() => {
  const waiting = needs ? needs.list.length : approvals.pending.length;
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
  // The board's approval boxes too: in a task's footer and in the Needs you list.
  for (const card of document.querySelectorAll<HTMLElement>(
    "[data-testid=approvals] [data-request], [data-testid=approval-box]",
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

const covered = $derived(approvals.pending.length > 0 && modal() !== null);
/** Requests still to answer: one just answered gets no toast while its card goes, before the core says it is resolved. */
const unanswered = $derived(approvals.pending.some((r) => !approvals.answering.has(r.id)));
const shown = $derived(
  notifier.toasts.filter(
    (t) => t.key !== APPROVALS_KEY || (unanswered && approvals.focused === null && !covered && !cardInSight()),
  ),
);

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
const urgent = $derived(shown.filter((t) => t.level !== "info"));
const polite = $derived(shown.filter((t) => t.level === "info"));

/** Reviews keeps its decision (Keep changes, Discard) at the bottom: the stack sits at the top there. */
const reviewsOpen = $derived(reviewing);
/** The gaps under and over the stack, as in the styles. */
const BOTTOM = 32;
const TOP = 44;
/** On the board: the gap between the stack and what it sits next to. */
const GAP = 8;
let stack = $state<HTMLElement>();
/**
 * The stack moves to the top while, at the bottom, it would cover what has
 * focus (WCAG 2.4.11). In Reviews it starts at the top, and goes to the
 * bottom only while the top would cover focus.
 */
let atTop = $state(false);

/**
 * On the board the stack lies over column 1, just above the Coordinator
 * field (in the list layout: over the list, above its foot): the decisions sit at the bottom of the sheet (columns 2 and 3), and
 * the field is where the person types. With the board hidden, column 1 is
 * under the sheet: the stack goes to the top there.
 */
let spot = $state<{ left: number; width: number; bottom: number; top: number; hidden: boolean } | null>(null);

function boardSpot(): typeof spot {
  // The board's column 1, or the list of the list layout: the stack sits over its foot there.
  const column = document.querySelector<HTMLElement>('[data-column="needs"], [data-toasts-over]');
  if (!column) return null;
  const box = column.getBoundingClientRect();
  const field = column
    .querySelector<HTMLElement>("[data-testid=coordinator-field], [data-toasts-above]")
    ?.getBoundingClientRect();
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
  if (board) spot = boardSpot();
  if (stack.contains(focus)) {
    // Focus on a toast: it stays where it is, except off Reviews' decision.
    if (reviewsOpen && !board) atTop = true;
    return;
  }
  if (spot?.hidden) {
    atTop = true;
    return;
  }
  const box = stack.getBoundingClientRect();
  const bottom = window.innerHeight - (spot?.bottom ?? BOTTOM);
  const top = spot?.top ?? TOP;
  const left = spot?.left ?? box.left;
  const right = spot ? spot.left + spot.width : box.right;
  const low = { left, right, top: bottom - box.height, bottom };
  const high = { left, right, top, bottom: top + box.height };
  // The focused control with its own row (a task box's Send, a card's Allow): the stack covers none of it.
  const around =
    focus instanceof HTMLElement && focus !== document.body ? (focus.closest("form, [role=group]") ?? focus) : null;
  const focused = around?.getBoundingClientRect() ?? null;
  atTop = reviewsOpen && !board ? !(focused && overlaps(high, focused)) : !!focused && overlaps(low, focused);
}

// Shown again: look once the cards are back on the page.
$effect(() => {
  if (!approvals.hidden) void tick().then(look);
});

// On the board: again when the Coordinator field opens or closes and when the sheet hides the board.
$effect(() => {
  if (!board) return;
  void workspace.project;
  void workspace.place.sheet;
  let gone = false;
  let resized: ResizeObserver | null = null;
  let hidden: MutationObserver | null = null;
  const again = () => untrack(place);
  void tick().then(() => {
    if (gone) return;
    const column = document.querySelector('[data-column="needs"], [data-toasts-over]');
    const field = column?.querySelector("[data-testid=coordinator-field], [data-toasts-above]");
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
  void shown.length;
  void reviewsOpen;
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

{#snippet toast(item: Toast)}
  <div class="toast {item.level}" data-testid="toast">
    <span class="dot" aria-hidden="true"></span>
    <p>{item.text}</p>
    <div class="actions">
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
      <button type="button" aria-label="Dismiss notification" onclick={() => notifier.dismiss(item.id)}
        ><Icon name="close" small /></button
      >
    </div>
  </div>
{/snippet}

{#if covered}
  {@const count = approvals.pending.length}
  <div class="banner" role="status" data-testid="approvals-banner">
    <span class="dot" aria-hidden="true"></span>
    <p>{count === 1 ? "1 approval waits" : `${count} approvals wait`}</p>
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
  <div aria-live="assertive">
    {#each urgent as item (item.id)}{@render toast(item)}{/each}
  </div>
  <div aria-live="polite">
    {#each polite as item (item.id)}{@render toast(item)}{/each}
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
  .notifications > div {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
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
    height: var(--ctl-lg);
    padding: 0 var(--sp-2) 0 var(--sp-4);
    color: var(--text);
    background: var(--s4);
    border-radius: var(--r-control);
    box-shadow: var(--card-shadow);
  }
  .banner .dot {
    background: var(--warn);
  }
  .toast {
    pointer-events: auto;
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    padding: var(--sp-2) var(--sp-2) var(--sp-2) var(--sp-4);
    color: var(--text);
    background: var(--s4);
    border-radius: 10px;
    box-shadow: var(--card-shadow);
    animation: toast-in var(--dur-3) var(--ease-out);
  }
  @keyframes toast-in {
    from {
      opacity: 0;
      transform: translateY(var(--sp-2));
    }
  }
  .dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--accent);
  }
  .attention .dot {
    background: var(--warn);
  }
  .error .dot {
    background: var(--danger);
  }
  p {
    margin: 0;
    flex: 1;
    overflow-wrap: anywhere;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 2px;
  }
  button {
    display: grid;
    place-items: center;
    min-width: var(--ctl);
    font: inherit;
    padding: var(--sp-1) var(--sp-2);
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
