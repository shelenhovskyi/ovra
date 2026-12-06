// Mirrors crates/core/src/protocol/policy.rs.

import type { ProjectId } from "./projects";

/** `auto` skips the question only in a sandboxed session with a limited network. */
export type PolicyAction = "auto" | "ask" | "deny";

export type PolicyRule = {
  /** A tool name, such as `Bash` or `Edit`. */
  tool: string;
  /**
   * A command prefix for Bash (the whole command with `exact`), a glob on the session-relative path for file tools, the URL's host for
   * WebFetch, `<remote> <branch>` (or `<remote> <prefix>/*`) for Push, a worker's push,
   * a key's name for UseKey, the netproxy adding a key; a folder's full path for ReadFolder and WriteFolder;
   * absent matches every call.
   */
  match?: string;
  action: PolicyAction;
  /**
   * A Bash match is the whole command, not a prefix: `npm test` then does not match `npm test -- -u`.
   * Only for Bash rules with a match.
   */
  exact?: true;
  /** Added by a person's "Always allow" on an approval, not in Settings. */
  from_approval?: true;
  /** When it was added, ms since the Unix epoch; set by the core, absent for rules from before. */
  added_ms?: number;
};

/**
 * How much a task's agent does without asking (ADR 0019, ADR 0024, ADR 0032), from the strictest; a
 * session's level decides its calls in place of the project's `quiet` and `ask_commands`. `auto`: Claude's
 * own auto mode decides, and only Ovra's switches ask.
 */
export type AccessLevel = "ask_first" | "edit_files" | "work_alone" | "auto" | "full_access" | "bypass";

/** A project's rules; the empty policy asks about everything. */
export type Policy = {
  rules: PolicyRule[];
  /** Quiet mode (ADR 0015): calls no rule decides run without asking when the sandbox contains them. */
  quiet?: true;
  /** With quiet mode: commands and web requests still ask; only reads, searches and edits in a separate copy run quietly. */
  ask_commands?: true;
  /** Access levels (quiet mode) count without a sandbox too: the person's opt-in. */
  unsandboxed?: true;
  /**
   * "Saved answers" (ADR 0019): this project's `auto` rules, folder rules and "Always allow" count
   * for its sessions without a sandbox. Absent, as stored before it existed: the same as `unsandboxed`. Sent as stored.
   */
  saved_answers?: boolean;
  /**
   * The person's second press (ADR 0019, D2): Work alone runs commands in a session without a
   * sandbox, with `unsandboxed` on. Off by default.
   */
  unsandboxed_commands?: boolean;
  /**
   * New tasks get full access (ADR 0019): set only through `new_tasks`, after the person's second
   * press; never on a remote machine (`levels` then leaves it out), never from the phone.
   */
  full_access?: boolean;
  /** New tasks get bypass (ADR 0024), on full access: set only through `new_tasks`, as `full_access`. */
  bypass?: boolean;
  /** New tasks get Auto (ADR 0032), on full access: set only through `new_tasks`, as `full_access`. */
  auto?: boolean;
  /**
   * The access level of the project's new tasks: another name for `quiet` and `ask_commands`
   * (`ask_first`: no quiet; `edit_files`: both; `work_alone`: quiet alone), which is all that is stored.
   * The core always sends it (absent from older cores). In `policy.set` it sets the two switches when it
   * differs from the stored level; when the switches changed instead, they hold. `bad_request` when
   * both changed and disagree, and for `full_access`.
   */
  new_tasks?: AccessLevel;
  /**
   * The core chose `new_tasks` (and `unsandboxed`) for this computer when the project was added
   * ("Suggested on this computer"). Cleared once either changes; a client cannot set it.
   */
  suggested?: boolean;
  /** The levels a task of this project may be given here, in order; ignored in `policy.set`. */
  levels?: AccessLevel[];
};

export type PolicyRequest =
  | { method: "policy.get"; params: { project: ProjectId } }
  /**
   * Replaces the policy; `bad_request` for rules that cannot mean what they say.
   * With `expected` (the policy the change was built from), `conflict` and nothing
   * kept when the stored policy differs (its `new_tasks` is not compared).
   */
  | { method: "policy.set"; params: { project: ProjectId; policy: Policy; expected?: Policy } };

export type PolicyResponse = { type: "policy.policy"; data: Policy };

export type PolicyEvent = { type: "policy.changed"; data: { project: ProjectId } };
