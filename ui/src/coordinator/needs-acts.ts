// The presses of the Coordinator's Needs you items (owner, 2026-12-11: "I understood nothing here"): the core
// names what each item is about (`needs_acts`, after the reply) and the card gets its one press where the person
// reads it: Look at a task's changes, Answer its question, Open it, or Archive tasks (Undo takes it back).

import type { Word } from "../kit/status";
import type { CoordinatorEntry, NeedsAct } from "../lib/protocol";

/** Each reply's item presses, by the reply's line id: the `needs_acts` line said for the same message after it. */
export function actsByReply(entries: readonly CoordinatorEntry[]): Map<number, NeedsAct[]> {
  const out = new Map<number, NeedsAct[]>();
  const replies = new Map<number, number>();
  for (const entry of entries) {
    if (entry.kind === "reply") replies.set(entry.reply_to, entry.id);
    else if (entry.kind === "needs_acts") {
      const reply = replies.get(entry.reply_to);
      if (reply !== undefined) out.set(reply, entry.acts);
    }
  }
  return out;
}

/** The word on an Open press, by what the task waits for now: its changes, its question, or anything else. */
export function openLabel(now: Word | null): string {
  if (now === "ready-for-review") return "Look";
  if (now === "asks-you" || now === "wants-approval") return "Answer";
  return "Open";
}
