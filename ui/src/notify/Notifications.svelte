<script lang="ts">
// Toasts for agent events, announced through live regions without taking
// focus. Requests for approval and errors are announced at once, the rest
// politely. The approvals toast steps aside while an approval card is on
// screen (a new request is then said politely, by itself, for screen
// readers); while a modal covers the window, a banner over it says that
// approvals wait, so a request is never hidden. While the list is in sight
// it says what waits, what is done and what to review: those toasts are then
// only said, and a system notification still comes while Ovra is behind.
import { tick, untrack } from "svelte";
import { approvalQueue } from "../approvals/queue.svelte";
import { registerCommand } from "../keys/commands";
import type { PermissionId, SessionId } from "../lib/protocol";
import { liveNeeds } from "../needs/live.svelte";
import { toolKey } from "../needs/queue";
import { showNeed } from "../needs/walk.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { APPROVALS_KEY, watchAgents } from "./agent-events";
import { Notifier, overlaps, type SystemNotifications, type Toast } from "./notifier.svelte";

/** What the list says too: requests, done tasks and sessions, changes to review. Not errors. */
function listSays(toast: Toast): boolean {
  if (toast.key === APPROVALS_KEY) return true;
  return toast.level !== "error" && (toast.key?.startsWith("task:") || toast.key?.startsWith("session:")) === true;
}

/** A notification opens its task, and the title counts the Needs you list. */
let { system }: { system?: SystemNotifications } = $props();

const { transport, workspace } = useOvra();
// svelte-ignore state_referenced_locally
const needs = liveNeeds(transport);
// svelte-ignore state_referenced_locally
const notifier = new Notifier(system);

/** Focuses the request the notification is about, not just the first one. */
function review(id: PermissionId): void {
  const need = needs.list.find((n) => n.key === toolKey(id));
  if (need) void showNeed(workspace, need);
}

function openReview(lead: SessionId): void {
  workspace.openSheet({ kind: "task", session: lead, tab: "review" });
}

$effect(() => watchAgents(transport, notifier, review, openReview));

// Seen from another tab or window too: "(2) Ovra" while two things wait in the Needs you list.
const approvals = approvalQueue(transport);
$effect(() => {
  const waiting = needs.list.length;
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

/** The list is on screen, not under something. */
function listInSight(): boolean {
  void looked;
  const column = document.querySelector<HTMLElement>("[data-toasts-over]");
  return column !== null && !column.hasAttribute("inert") && inSight(column);
}

const covered = $derived(approvals.pending.length > 0 && modal() !== null);
/** Requests still to answer: one just answered gets no toast while its card goes, before the core says it is resolved. */
const unanswered = $derived(approvals.pending.some((r) => !approvals.answering.has(r.id)));
const listed = $derived(listInSight());
const shown = $derived(
  notifier.toasts.filter(
    (t) =>
      !(listed && listSays(t)) &&
      (t.key !== APPROVALS_KEY || (unanswered && approvals.focused === null && !covered && !cardInSight())),
  ),
);
/** Said only, for screen readers: the list shows them. Requests are said by `said`. */
const onlySaid = $derived(listed ? notifier.toasts.filter((t) => listSays(t) && t.key !== APPROVALS_KEY) : []);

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
// looked at again whenever an approval box comes or goes, while the toast waits.
const asking = $derived(notifier.toasts.some((t) => t.key === APPROVALS_KEY));
$effect(() => {
  if (!asking || typeof MutationObserver === "undefined") return;
  const box = "[data-testid=approval-box]";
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
  void shown.length;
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
  <div class="visually-hidden" aria-live="polite" data-testid="toasts-said">
    {#each onlySaid as item (item.id)}<p>{item.text}</p>{/each}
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
