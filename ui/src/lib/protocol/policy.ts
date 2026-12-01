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
};

/** A project's rules; the empty policy asks about everything. */
export type Policy = {
  rules: PolicyRule[];
  /** Quiet mode (ADR 0015): calls no rule decides run without asking when the sandbox contains them. */
  quiet?: true;
  /** With quiet mode: commands and web requests still ask; only reads, searches and edits in a separate copy run quietly. */
  ask_commands?: true;
  /** Rules, "Always allow" and quiet reads count without a sandbox too: the person's opt-in. */
  unsandboxed?: true;
};

export type PolicyRequest =
  | { method: "policy.get"; params: { project: ProjectId } }
  /**
   * Replaces the policy; `bad_request` for rules that cannot mean what they say.
   * With `expected` (the policy the change was built from), `conflict` and nothing
   * kept when the stored policy differs.
   */
  | { method: "policy.set"; params: { project: ProjectId; policy: Policy; expected?: Policy } };

export type PolicyResponse = { type: "policy.policy"; data: Policy };

export type PolicyEvent = { type: "policy.changed"; data: { project: ProjectId } };
