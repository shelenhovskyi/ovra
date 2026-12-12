// Mirrors crates/protocol/src/audit.rs: the audit log's schema and `audit.*`.

import type { Agreed, SandboxReport, SessionId, SessionMode } from "./agents";
import type { Author, EntryId } from "./board";
import type { ServerId as LspServerId } from "./lsp";
import type { TaskId } from "./orchestration";
import type { AccessLevel, Policy, PolicyRule } from "./policy";
import type { ProjectId } from "./projects";
import type { ReviewId } from "./review";
import type { ServerId, StartedBy } from "./servers";

export type AuditEntry = {
  seq: number;
  at_ms: number;
  project: ProjectId;
  session: SessionId | null;
  event: AuditEvent;
};

export type AuditEvent =
  | { kind: "session_started"; mode: SessionMode; trusted: boolean; sandbox: SandboxReport | null }
  | {
      kind: "tool_decided";
      tool: string;
      input: AuditInput;
      allowed: boolean;
      by: DecidedBy;
      /** The task's access level when it was decided; absent in older entries. */
      level?: AccessLevel;
      /** The person's own words with a denial, redacted and cut to 4 KiB. */
      note?: string;
    }
  | { kind: "trust_changed"; trusted: boolean; fingerprint: string | null }
  | { kind: "policy_changed"; policy: Policy }
  /**
   * The person set the entry's session to `level` (ADR 0019), from `from` (null: the project's). Here
   * and in the next three, `phone` names the paired phone that made the change (ADR 0014).
   */
  | { kind: "access_changed"; from: AccessLevel | null; level: AccessLevel; phone?: string }
  /** The person let the task use `path` beyond its boundary (`agents.grant`). */
  | { kind: "granted"; path: string; write?: boolean; phone?: string }
  /** The person took `path` back from the task (`agents.revoke`). */
  | { kind: "revoked"; path: string; phone?: string }
  /** The person accepted `item` of an agreement for the task (`agents.agree`). */
  | { kind: "agreed"; item: Agreed; phone?: string }
  /** `by` added `rule` from an approval ("Always allow"); the entry's session is the one that asked. */
  | { kind: "rule_added"; rule: PolicyRule; by: DecidedBy }
  | {
      kind: "review_decided";
      review: ReviewId;
      action: ReviewAction;
      /** The item's files when it was decided (a partly kept item's without those not copied), the first 200. */
      files?: string[];
      /** How many files are not in `files`. */
      more_files?: number;
      /** The person's words with `changes_asked`, redacted and cut to 4 KiB. */
      note?: string;
    }
  | { kind: "network_refused"; host: string; reason: string }
  | { kind: "secret_used"; name: string; host: string }
  | { kind: "server_started"; server: ServerId; name: string; generation: number; by: StartedBy }
  /** `code` is null when it was killed by a signal. */
  | { kind: "server_stopped"; server: ServerId; name: string; generation: number; code: number | null }
  /** The session may reach the server on `localhost:<port>` while this generation runs. */
  | { kind: "loopback_granted"; server: ServerId; port: number; generation: number }
  | { kind: "loopback_revoked"; server: ServerId; port: number; generation: number }
  /** A public link to the server opened (docs/specs/tunnels.md). */
  | { kind: "public_link_opened"; server: ServerId; name: string; url: string; generation: number }
  /** An agent launched a desktop app (docs/specs/desktop-apps.md). */
  | { kind: "desktop_app_launched"; app: string; name: string; command: string[]; cwd: string }
  /** `why`: person, agent, quit or session. */
  | { kind: "desktop_app_closed"; app: string; name: string; why: string }
  /** `why`: person, agent, server, program or session. */
  | { kind: "public_link_closed"; server: ServerId; name: string; url: string; why: string }
  /** A language server for the project's files; `sandbox` is null without one. */
  | { kind: "language_server_started"; server: LspServerId; name: string; language: string; sandbox: string | null }
  /** `reason` says why it failed; null when it was stopped or exited cleanly. */
  | { kind: "language_server_stopped"; server: LspServerId; name: string; language: string; reason: string | null }
  /** A worker's changes went out: the person's `pr.create` or `pr.update`, or the worker's `push` after the `Push` decision before it. */
  | { kind: "branch_pushed"; review: ReviewId; remote: string; branch: string; commit: string }
  /** A worker's `merge` moved the local branch `branch` from `old` to `commit`, a merge of `from`. */
  | { kind: "branch_merged"; review: ReviewId; from: string; branch: string; old: string; commit: string }
  /** The person opened a pull request of a worker's item. */
  | { kind: "pull_request_opened"; review: ReviewId; remote: string; number: number; url: string }
  | {
      kind: "pull_request_merged";
      review: ReviewId;
      number: number;
      url: string;
      head: string;
      agreed: boolean;
      queued: boolean;
    }
  /** An agent's reply to a pull request comment, posted on the server as the person. */
  | { kind: "pull_request_reply_posted"; review: ReviewId; number: number; url: string; comment: string }
  /** An entry on a task's board; `text` without header values or token-like words, cut to 4 KiB. */
  | {
      kind: "board_entry";
      task: TaskId;
      entry: EntryId;
      author: Author;
      what: BoardEntryKind;
      text: string;
      /** The paired phone the person wrote it from. */
      phone?: string;
    }
  /** Whether the session's browser may load an origin that is not a granted server. */
  /** `script`: about running a script on a page the person typed into, not about opening it. */
  | { kind: "browser_navigation"; origin: string; allowed: boolean; by: NavigationBy; script?: boolean }
  /** The person's message to the Coordinator became this task instead of an answer; `reason` says why (redacted, cut). */
  | { kind: "coordinator_started_task"; reason: string }
  /** The person ran `command` with `!` in a task's reply box, in its sandbox where there is one; without secret-looking words, cut to 4 KiB. */
  | { kind: "person_command"; command: string }
  /** The check before review started `command` where the task works (without a sandbox where there is none). */
  | { kind: "check_ran"; command: string }
  /** An extension's background command failed, in Ovra's words; `turned_off` after five failures in a row. */
  | { kind: "extension_failed"; ext: string; name: string; reason: string; turned_off?: boolean };

/** Never file contents; other inputs redacted and cut to 4 KiB. */
export type AuditInput = { kind: "file"; path: string; sha256: string | null } | { kind: "json"; text: string };

export type DecidedBy =
  | { kind: "person" }
  /** A person on a paired phone (ADR 0014), by the phone's name. */
  | { kind: "phone"; device: string }
  | { kind: "policy"; rule: string }
  | { kind: "role" }
  | { kind: "session_ended" };

/** Who decided a browser navigation; `no_answer` and `session_ended` refuse. */
export type BoardEntryKind = "claim" | "release" | "question" | "answer" | "note" | "ovra";

export type NavigationBy = "person" | "no_answer" | "session_ended";

export type ReviewAction =
  | "approved"
  | "partly_approved"
  | "rejected"
  | "undone_reject"
  | "taken"
  | "undone_take"
  | "hunk_discarded"
  | "undone_discard"
  | "undone_keep"
  | "auto_kept"
  /** The person asked the agent for changes; the entry's `note` holds their words. */
  | "changes_asked"
  /** The task's coordinator kept a part's changes on the person's words (ADR 0030); `note` holds them. */
  | "coordinator_kept"
  | "coordinator_discarded";

/** `newest_first` without `before` opens the end of the log; `before` pages back. */
export type AuditOrder = "oldest_first" | "newest_first";

export type AuditRequest = {
  method: "audit.list";
  /**
   * Entries with a `seq` above `after` and below `before`, the first `limit` (at most 500, the default) in
   * `order` (`oldest_first` by default).
   */
  params: {
    project: ProjectId;
    after?: number | null;
    before?: number | null;
    order?: AuditOrder;
    limit?: number | null;
    /** Only this session's entries, for "What it did without asking". */
    session?: SessionId;
  };
};

export type AuditResponse = { type: "audit.entries"; data: AuditEntry[] };

export type AuditLogEvent = { type: "audit.appended"; data: AuditEntry };
