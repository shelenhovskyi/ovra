// Opening a task or one of its agents from the list or a task's conversation
// (owner, 2026-12-08): a chat that is already on screen washes once to show
// where it is. An agent opens in the centre only (owner, 2026-12-09: two chats
// on screen are too many), its header's chevron back to its task.

import { flash } from "../kit/flash";
import type { SessionId } from "../lib/protocol";
import type { Workspace } from "../shell/workspace.svelte";

/** The chat of `id` is on screen already: it washes, and true; else false and nothing happens. */
export function flashIfOpen(workspace: Workspace, id: SessionId): boolean {
  if (workspace.place.sheet !== null || workspace.selected !== id) return false;
  flash(document.querySelector("[data-testid=centre-place]"));
  return true;
}
