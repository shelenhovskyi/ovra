// Words for Claude accounts: how each one stands, and how to sign in to it.

import type { AccountState } from "../../lib/protocol";
import { paidShort, signInCommand } from "./claude-texts";

/** One line on whether the account can run sessions, and a command if one fixes it. */
export function accountStatus({ account, setup }: AccountState): {
  text: string;
  ok: boolean;
  command?: string;
  /** Sign in signs it in with one press (sign-in.svelte.ts): for the sandbox, or in a terminal of the open project. */
  signIn?: boolean;
} {
  switch (setup.state.state) {
    case "ready": {
      const paid = paidShort(setup);
      return { text: paid ? `Signed in, ${paid}` : "Signed in", ok: true };
    }
    case "signed_out":
      return { text: "Not signed in", ok: false, command: signInCommand(account.config_dir), signIn: true };
    case "signed_out_in_sandbox":
      return { text: "Not signed in for the sandbox", ok: false, signIn: true };
    case "not_found":
      return { text: "claude was not found", ok: false };
    case "outdated":
      return { text: `claude is too old (needs ${setup.state.minimum})`, ok: false, command: "claude update" };
    case "too_new":
      return { text: "claude is newer than Ovra supports", ok: false };
    case "broken":
      return { text: setup.state.message, ok: false };
  }
}

function shortProblem(text: string): string {
  return text.replace(/[.:].*$/, "").toLowerCase();
}

/** The accounts in one line: each name, with what is wrong if anything. */
export function accountsSummary(states: AccountState[]): string {
  return states
    .map((state) => {
      const status = accountStatus(state);
      return status.ok ? state.account.name : `${state.account.name} (${shortProblem(status.text)})`;
    })
    .join(", ");
}

/** A name for a found folder: `/home/me/.claude-work` is "Work". */
export function nameFromFolder(path: string): string {
  const base = path.split(/[\\/]/).filter(Boolean).pop() ?? "";
  const rest = base.replace(/^\.?claude/i, "").replace(/^[-_. ]+/, "");
  if (!rest) return "Claude";
  return rest.charAt(0).toUpperCase() + rest.slice(1);
}
