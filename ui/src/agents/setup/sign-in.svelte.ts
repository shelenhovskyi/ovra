// Signing a Claude account in with one press (docs/research/manual-steps.md,
// rows 24 and 26), wherever Ovra says an account is signed out: a task's
// card, the new-task box, Settings > Agents. Where the sandbox keeps
// Claude's sign-in in its own file, Ovra signs in for it (`agents.sign_in`);
// otherwise Claude's own `claude auth login` runs in a terminal of the open
// project, where the person finishes it in the browser. Ovra never sees the
// sign-in (ADR 0006): it only checks the accounts again until the account
// is ready, and tells whoever asked to go on.

import { unowned } from "../../kit/unowned.svelte";
import { CoreError, type Transport } from "../../lib/transport";
import type { Workspace } from "../../shell/workspace.svelte";
import { openTerminalIn } from "../../terminal/open-in";
import { type Accounts, claudeAccounts, DEFAULT_ACCOUNT } from "./claude-accounts.svelte";
import { signInCommand } from "./claude-texts";

/** How often the accounts are checked while the person signs in in a terminal. */
export const CHECK_MS = 3000;
/** How long Ovra keeps checking: Claude's own sign-in gives up after as long. */
export const GIVE_UP_MS = 10 * 60 * 1000;

/** Opens a terminal of the project with `command` typed and run. */
export type Terminal = (command: string) => void;

export class SignIn {
  /** The account being signed in, null while none is. */
  account = $state<string | null>(null);
  /** Why the last sign-in failed, and for which account. */
  #error = $state<{ account: string; text: string } | null>(null);
  #timer: ReturnType<typeof setTimeout> | null = null;
  /** Who goes on once the account is ready, by account; each forgets its own. */
  #then = new Map<string, Set<() => void>>();

  constructor(private readonly accounts: Accounts) {}

  /** Why `account`'s last sign-in failed, null when it did not. */
  error(account: string | null): string | null {
    return this.#error?.account === (account ?? DEFAULT_ACCOUNT) ? this.#error.text : null;
  }

  /** Whether `account` (null: the default) is being signed in. */
  waiting(account: string | null): boolean {
    return this.account === (account ?? DEFAULT_ACCOUNT);
  }

  /** The terminal command for `account`, or null when Ovra signs it in itself. */
  command(account: string | null): string | null {
    const state = this.accounts.state(account);
    if (state?.setup.state.state === "signed_out_in_sandbox") return null;
    return signInCommand(state?.account.config_dir ?? null);
  }

  /**
   * Signs `account` in (in `terminal` unless Ovra does it itself), then
   * calls `goOn`, fixed at the press, once it is ready. Returns a function
   * that forgets `goOn`: the card it was pressed on went.
   */
  start(account: string | null, terminal: Terminal, goOn?: () => void): () => void {
    const id = account ?? DEFAULT_ACCOUNT;
    // Another account signs in: one at a time, and this press does nothing.
    if (this.account !== null && this.account !== id) return () => {};
    const then = goOn ? () => goOn() : null;
    if (then) {
      const waiting = this.#then.get(id) ?? new Set();
      waiting.add(then);
      this.#then.set(id, waiting);
    }
    const forget = () => {
      if (then) this.#then.get(id)?.delete(then);
    };
    // The same account already signs in: this caller waits with it.
    if (this.account === id) return forget;
    this.account = id;
    this.#error = null;
    const command = this.command(account);
    if (command === null) {
      void this.accounts
        .signIn(id)
        .catch((err: unknown) => {
          this.#error = { account: id, text: message(err) };
        })
        .then(() => this.settle(id));
      return forget;
    }
    terminal(command);
    const until = Date.now() + GIVE_UP_MS;
    const check = async (): Promise<void> => {
      this.#timer = null;
      try {
        await this.accounts.load();
      } catch {
        // A check that failed is tried again with the next one.
      }
      if (this.account !== id) return;
      if (this.ready(id) || Date.now() >= until) this.settle(id);
      else this.#timer = setTimeout(() => void check(), CHECK_MS);
    };
    this.#timer = setTimeout(() => void check(), CHECK_MS);
    return forget;
  }

  /** The wait ended: those waiting go on if the account is ready. */
  private settle(id: string): void {
    if (this.account !== id) return;
    this.account = null;
    const then = [...(this.#then.get(id) ?? [])];
    this.#then.delete(id);
    if (this.ready(id)) for (const call of then) call();
  }

  /** Stops checking (tests, and a window that closes). */
  stop(): void {
    if (this.#timer) clearTimeout(this.#timer);
    this.#timer = null;
    this.account = null;
    this.#then.clear();
  }

  private ready(id: string): boolean {
    return this.accounts.state(id)?.setup.state.state === "ready";
  }
}

/**
 * A terminal of the open project for the sign-in, shown in the side; null
 * while no project is open, where the command stays words to run.
 * `before` runs first (Settings closes so the terminal shows).
 */
export function projectTerminal(workspace: Workspace, before?: () => void): Terminal | null {
  if (!workspace.project) return null;
  return (command) => {
    before?.();
    openTerminalIn("", { run: command });
    workspace.setSide({ open: true, tab: "terminal", scope: "project" });
  };
}

function message(err: unknown): string {
  if (err instanceof CoreError) return err.error.message;
  if (err instanceof Error) return err.message;
  if (err && typeof err === "object" && "message" in err) return String((err as { message: unknown }).message);
  return String(err);
}

const instances = new WeakMap<Transport, SignIn>();

/** The one sign-in of `transport`'s accounts, so each place shows the same wait. */
export function claudeSignIn(transport: Transport): SignIn {
  let signIn = instances.get(transport);
  if (!signIn) {
    signIn = unowned(() => new SignIn(claudeAccounts(transport)));
    instances.set(transport, signIn);
  }
  return signIn;
}
