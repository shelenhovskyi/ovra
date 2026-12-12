import type { SessionId, SessionMode } from "./agents";
import type { FileContent } from "./fs";
import type { Hunk } from "./git";
import type { PullRequest } from "./pr";
import type { ProjectId } from "./projects";

export type ReviewId = string;

/**
 * `partly_approved`: approved, but some of a worker's files were not copied (`not_copied`); they wait for `review.resolve`.
 * `published`: a worker's changes were pushed as a pull request (`pull_request`); keep and discard stay available.
 */
export type ReviewState = "open" | "approved" | "partly_approved" | "rejected" | "published";

export type ChangeKind = "added" | "modified" | "deleted" | "renamed";

/** `outside`: the person, a formatter or git; never reverted automatically (ADR 0005). */
export type ChangedBy = "agent" | "outside" | "both";

export type FileChange = {
  /** Relative to the project root. */
  path: string;
  kind: ChangeKind;
  /** The old path of a rename. */
  from: string | null;
  by: ChangedBy;
  additions: number;
  deletions: number;
  /** A worker's file the direct session also changed: it waits for that session's review. */
  blocked: boolean;
  /** The file, or the old path of a rename, is a protected path (agent configuration, tool folders); approve applies it only with `include_protected`. */
  protected: boolean;
};

export type ReviewItem = {
  id: ReviewId;
  project: ProjectId;
  session: SessionId;
  mode: SessionMode;
  state: ReviewState;
  /** The agent's own summary from `request_review`. */
  summary: string | null;
  /**
   * Since when it waits for the person, ms since the Unix epoch: its agent asked for a review, or its
   * session's turn or the session itself ended, whichever came last. Absent while the session's first
   * turn runs, and for items saved before it was kept.
   */
  ready_ms?: number;
  files: FileChange[];
  /** The last reject can be undone (`review.undo_reject`): a direct session's until the next decision, a worker's for a day while its copy is there. */
  can_undo: boolean;
  /** A worker's files approve did not copy (including protected files not included); the worker's version stays in its diff. */
  not_copied: string[];
  /** The last `review.take` can be undone (`review.undo_take`). */
  can_undo_take: boolean;
  /** The last `review.discard_hunk` can be undone (`review.undo_discard`). */
  can_undo_discard: boolean;
  /**
   * The keep can be undone (`review.undo_keep`): it made no commit, and
   * neither the agent nor another keep in the project came after it.
   */
  can_undo_keep: boolean;
  /** A worker's kept changes can still become a pull request (`pr.create`): its folder still holds them. */
  can_publish_kept: boolean;
  /**
   * An open worker item's files as listed here; `review.approve` sends it
   * back and is refused if the worker's files changed since. For an open
   * direct item with protected files: those files, which an approve that
   * includes them sends back. Null otherwise.
   */
  fingerprint: string | null;
  /**
   * Files of the repository's git folder or hooks folder (hooks, config)
   * that changed since the session started. No diff shows them, and
   * approve and reject never touch them: the person checks them.
   */
  git_changes: GitFileChange[];
  /** Hooks and config could not be compared: `git_changes` may be incomplete. */
  git_unchecked: boolean;
  /** The pull request a worker's item was published as; absent without one. */
  pull_request?: PullRequest;
  /** The project's check, run when a worker asked for review or a person's own agent ended a turn with changes; absent without one. */
  check?: ReviewCheck;
  /** Every repository of a task across repositories, the main one first; its session has one item per repository. Absent for one. */
  task_repos?: ProjectId[];
  /**
   * An open worker item whose project changed since its base (`docs/specs/main-moved.md`).
   * Only `review.list` and `review.updated` fill it.
   */
  behind?: Behind;
  /**
   * An open item whose session's latest turn followed an earlier one:
   * `review.last_step` lists only what that turn changed, `review.diff` with
   * `last_step` shows it.
   */
  last_step?: boolean;
  /** Ovra kept it by "Keep changes: Automatically" (docs/specs/auto-keep.md), not the person's own Keep. */
  auto_kept?: boolean;
  /** Closed by Ovra because every change of it was already in the project: nothing was copied (docs/specs/auto-keep.md). */
  in_project?: boolean;
  /** The commit message the agent asked Keep to commit its changes with, as the person asked (`docs/specs/task-git.md`). */
  commit?: string;
  /** After that commit, Ovra pushes the folder's branch. */
  push?: boolean;
  /** With "Keep changes: Automatically", why Ovra left this open item for the person. */
  held?: Held;
  /** The project's check before Keep reads this open item now (ADR 0033): Keep waits until it ends. */
  checking?: boolean;
};

/** Why Ovra did not keep an item by itself (docs/specs/auto-keep.md). */
export type Held =
  | { kind: "protected" }
  | { kind: "git" }
  | { kind: "check" }
  /** The first warning that held it; absent in an item looked at before Ovra said which. */
  | { kind: "tests"; warning?: ReviewWarning }
  | { kind: "clash"; files: string[] }
  | { kind: "checker" }
  /** The task's first push to its pull request below Auto: it waits for the person's Keep. */
  | { kind: "push" };

/** How far the project moved on since a worker's base. */
export type Behind = {
  /** Files of the project, uncommitted ones too, that differ from the worker's base. */
  files: number;
  /** The worker's files among them: Keep would not copy these, unless `merges`. */
  clashes: string[];
  /** A part of a split task: Keep brings the project's changes in itself when they merge cleanly (docs/specs/keep-all-parts.md). */
  merges?: boolean;
};

/**
 * `not_run`: it could not run here (no sandbox for it, for example); `detail` says why.
 * `asks`: it would run on this computer as the person and waits for `review.run_check` with its command.
 */
export type ReviewCheckState = "running" | "passed" | "failed" | "not_run" | "asks";

/** One run of the project's check (`.ovra/check.json`); its output comes from `review.check_log`. */
export type ReviewCheck = {
  state: ReviewCheckState;
  /** The command as the person wrote it. */
  command: string;
  /** Why it failed, in words. */
  detail?: string;
  /** It judged files that changed since; `review.run_check` runs it again. */
  stale?: boolean;
  /** It took far longer than the project's check usually does; absent otherwise. */
  slow?: SlowCheck;
};

/** How long a slow check took, next to how long it usually takes. */
export type SlowCheck = { took_secs: number; usual_secs: number };

/** What a line or file of the agent's diff does to the project's tests and checks. */
export type ReviewWarningKind =
  | "test_deleted"
  | "test_edited"
  | "assertion_removed"
  | "test_skipped"
  | "check_silenced"
  | "check_config"
  /** An added line looks like a key or password; `text` says what it looks like ("an AWS key"), never the line. */
  | "key";

/** One thing to look at closely; `line` from 1, in the base version with `old`. `text` comes from the agent: plain text only. */
export type ReviewWarning = {
  kind: ReviewWarningKind;
  path: string;
  line?: number;
  old?: boolean;
  text?: string;
};

/** A changed file of the git folder or hooks folder, such as `.git/hooks/pre-commit`. */
export type GitFileChange = { path: string; kind: ChangeKind };

/** The person's comment on one line: from 1, in the agent's version, or with `old` in the base (a removed line). */
export type LineComment = { path: string; line: number; old?: boolean; text: string };

export type ReviewRequest =
  | { method: "review.list"; params: { project: ProjectId } }
  /** With `last_step`, only what the session's latest turn changed in the file. */
  | { method: "review.diff"; params: { id: ReviewId; path: string; last_step?: boolean } }
  /** The item's files as the session's latest turn changed them; `not_found` without an earlier turn. */
  | { method: "review.last_step"; params: { id: ReviewId } }
  /**
   * A file the open item changed, as it is in the task's copy, read-only;
   * `not_found` for any other path. `mtime_ms` is 0.
   */
  | { method: "review.file"; params: { id: ReviewId; path: string } }
  /**
   * With `commit`, commits the agent's files with that message. A worker's
   * item, and a direct item's `include_protected`, need the `fingerprint`
   * the person reviewed. Without
   * `include_protected`, a worker's protected files are not copied (they
   * wait in `not_copied`) and a direct item with protected files is refused.
   */
  | {
      method: "review.approve";
      params: { id: ReviewId; commit: string | null; fingerprint?: string | null; include_protected?: boolean };
    }
  | { method: "review.reject"; params: { id: ReviewId } }
  /** Puts back what the last reject reverted; files changed since come back as conflicts. */
  | { method: "review.undo_reject"; params: { id: ReviewId } }
  /** The person is done with what a partly approved item did not copy: it becomes approved. */
  | { method: "review.resolve"; params: { id: ReviewId } }
  /**
   * Puts the worker's version over the person's for what a partly approved
   * item left; files the worker changed since come back as conflicts.
   * Protected files are copied only with `include_protected`.
   */
  | { method: "review.take"; params: { id: ReviewId; include_protected?: boolean } }
  /** Puts back the person's versions from just before the last take. */
  | { method: "review.undo_take"; params: { id: ReviewId } }
  /**
   * Takes back the keep: the item is open again with the same changes. A
   * worker's copied files go back to the person's versions (one changed
   * since stays, as a conflict); a direct session's files stay on disk.
   */
  | { method: "review.undo_keep"; params: { id: ReviewId } }
  /**
   * Throws away one hunk of an open item's file, as `review.diff` showed it,
   * in the agent's workspace. An added or deleted file goes back as a whole.
   * Refused while the agent works, for a rename, for a direct item's file
   * changed only outside the agent, and when the file no longer holds it.
   * With `expected`, a worker item's fingerprint the person looked at:
   * refused (`conflict`) when its files are no longer those.
   */
  | { method: "review.discard_hunk"; params: { id: ReviewId; path: string; hunk: Hunk; expected?: string } }
  /** Puts back the file of the last discard, if nobody changed it since; `expected` as for a discard. */
  | { method: "review.undo_discard"; params: { id: ReviewId; expected?: string } }
  /**
   * The same session continues with the comment and the comments on lines,
   * as one message; `text` may be empty when `lines` is not. A decided item
   * stays decided.
   */
  | { method: "review.comment"; params: { id: ReviewId; text: string; lines?: LineComment[] } }
  /** The last lines of the item's check output. */
  | { method: "review.check_log"; params: { id: ReviewId } }
  /** Runs the project's check again for an open item (once its agent's turn ends). Answers `ok`. */
  | { method: "review.run_check"; params: { id: ReviewId; command?: string } }
  /** What the agent's changes do to the project's tests and checks. */
  | { method: "review.warnings"; params: { id: ReviewId } }
  /** The `key` warning at `line` of `path` is fine: that line's text is not warned about again in this task. Answers `ok`. */
  | { method: "review.key_fine"; params: { id: ReviewId; path: string; line: number } }
  /**
   * Brings the project's changes since a worker's base into its worktree, merged with the worker's.
   * Conflicting files are written (with markers) only with `conflicts`.
   */
  | { method: "review.update"; params: { id: ReviewId; conflicts?: boolean } }
  /** Whether Ovra keeps a task's changes by itself once ready and passing; on by default. */
  | { method: "review.auto_keep" }
  | { method: "review.set_auto_keep"; params: { on: boolean } };

export type ReviewResponse =
  | { type: "review.list"; data: ReviewItem[] }
  /** For a worker's item, and a direct one with protected files, the item's fingerprint the diff was read with. */
  | { type: "review.diff"; data: { path: string; patch: string; fingerprint?: string | null } }
  | { type: "review.last_step"; data: { files: FileChange[] } }
  | { type: "review.file"; data: FileContent }
  /** After approve, reject or undo; `conflicts` are files left for the person, `restored` what a reject restored or an undo put back. */
  | { type: "review.done"; data: { item: ReviewItem; conflicts: string[]; restored: string[] } }
  /** Stdout and stderr merged, oldest first. */
  | { type: "review.check_log"; data: { lines: string[] } }
  | { type: "review.warnings"; data: { warnings: ReviewWarning[] } }
  /** After `review.update`: `files` that came in, `conflicts` written with markers when `written`, else why nothing was. */
  | { type: "review.updated"; data: { item: ReviewItem; files: number; conflicts: string[]; written: boolean } }
  | { type: "review.auto_keep"; data: { on: boolean } };

export type ReviewEvent =
  /** Re-fetch the list. */
  | { type: "review.changed"; data: { project: ProjectId; id: ReviewId } }
  /** An agent asked for review of `id`; follows its `review.changed`, for notifications. */
  | { type: "review.requested"; data: { project: ProjectId; id: ReviewId } };
