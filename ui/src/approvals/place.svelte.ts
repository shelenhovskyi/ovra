// Where the approval cards show (docs/specs/task-view.md): inside the open
// task's conversation, between what the agent said and the reply box, or at
// the top of the Agents column when no task is open; in Code with the Agents
// column hidden, over the corner of the code (`float`), before all else; in
// Tasks beside the new-task box, one line instead (`start`). The Agents panel says
// which task is open and where its slot is; the one Approvals section moves
// there (`placeIn`), so its checks (the wait, what was seen) stay as they are.

import type { Attachment } from "svelte/attachments";
import type { SessionId } from "../lib/protocol";

class ApprovalPlace {
  /** The session the Agents panel shows, or null for its list. */
  task = $state<SessionId | null>(null);
  /** The window is tall enough for the cards in a task (ROOMY_PX); a short one keeps them at the top. */
  roomy = $state(true);
  /** The element in that session's view that takes the cards. */
  slot = $state<HTMLElement | null>(null);
  /** The box over the code that takes the cards while Code hides the Agents column; set by the shell. */
  float = $state<HTMLElement | null>(null);
  /**
   * Beside the new-task box in Tasks' two panes, with no task open: the place
   * for one line that says how many tasks need you, never the cards, so the
   * task list beside it does not move; set by the panel.
   */
  start = $state<HTMLElement | null>(null);
  /** Opens a session in the Agents panel, or its list (null); set by the panel. */
  open: ((id: SessionId | null) => void) | null = null;
}

export const approvalPlace = new ApprovalPlace();

/** The window height, in px, from which a task's cards show in it. */
export const ROOMY_PX = 560;

/**
 * Moves the node into `slot` while there is one, and back to where it was
 * rendered otherwise. A comment marks its own place. The node is the one
 * root of its component, so Svelte removes it wherever it is. Focus inside
 * the node stays where it was: a browser drops it when an element moves.
 */
export function placeIn(slot: HTMLElement | null): Attachment<HTMLElement> {
  return (node) => {
    const home = document.createComment("approvals");
    node.before(home);
    if (slot) keepingFocus(node, () => slot.append(node));
    return () => {
      // Back home first: the slot may be on its way out with its view.
      if (home.isConnected) keepingFocus(node, () => home.replaceWith(node));
      else home.remove();
    };
  };
}

function keepingFocus(node: HTMLElement, move: () => void): void {
  const active = document.activeElement;
  const inside = active instanceof HTMLElement && node.contains(active) ? active : null;
  move();
  if (inside?.isConnected && document.activeElement !== inside) inside.focus({ preventScroll: true });
}
