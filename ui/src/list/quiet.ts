// Whether a project's block draws as one quiet line (docs/specs/several-projects.md,
// item 3): the one rule, from the same facts the rest of the window goes by,
// so a project never shrinks while something in it is new, at work or waits.

import { atWork } from "../kit/status";
import type { SessionInfo } from "../lib/protocol";

/** What a project's block knows, each fact from its one source. */
export type BlockFacts = {
  /** Several projects are open: only then has the block a head to shrink to. */
  head: boolean;
  /** Task rows drawn outside the folded "N done" (Needs you and the others). */
  rows: number;
  /** The person opened its "N done" or its "Later" fold. */
  foldOpen: boolean;
  /**
   * What waits for the person in this project: its entries in the one Needs
   * you list (`needs/live.svelte.ts`, by `projectOfNeed`) and the tasks its
   * Coordinator proposed that wait for Start.
   */
  waits: number;
  /** The Coordinator's replies the person has not read (the core's count, `coordinator.read`). */
  unread: number;
  /** The project's sessions the list shows; `setupFailed`: its copy could not be set up (it waits, not works). */
  sessions: readonly (Pick<SessionInfo, "status" | "background" | "plan_wait_ms"> & { setupFailed?: boolean })[];
  /** The Coordinator is answering the person now. */
  answering: boolean;
  /** The Coordinator's box keeps a draft the person has not sent. */
  draft: boolean;
  /** A done task's changes were kept and not committed yet: the keep can still be undone. */
  keptUncommitted: boolean;
};

/** Whether the block is quiet: nothing in the project is new, at work or waits, and nothing of it is open. */
export function quiet(facts: BlockFacts): boolean {
  if (!facts.head || facts.rows > 0 || facts.foldOpen) return false;
  if (facts.waits > 0 || facts.unread > 0 || facts.answering || facts.draft || facts.keptUncommitted) return false;
  return !facts.sessions.some((s) => atWork(s, s.setupFailed ?? false));
}
