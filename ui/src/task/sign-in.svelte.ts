// A task stopped because its Claude account is signed out (docs/research/
// manual-steps.md, row 24): one press signs it in and the task goes on by
// itself. Where the sandbox keeps Claude's sign-in in its own file, Ovra
// signs in for it (`agents.sign_in`); otherwise Claude's own
// `claude auth login` runs in a terminal of the project, where the person
// finishes it in the browser. Ovra never sees the sign-in (ADR 0006): it
// only checks the account again until it is ready, then asks the task's
// last request again.

import type { Accounts } from "../agents/setup/claude-accounts.svelte";
import { signInCommand } from "../agents/setup/claude-texts";

/** How often the account is checked while the person signs in in a terminal. */
export const CHECK_MS = 3000;
/** How long Ovra keeps checking: Claude's own sign-in gives up after as long. */
export const GIVE_UP_MS = 10 * 60 * 1000;

export class SignIn {
  /** Signing in: the press is taken, and the button says so. */
  busy = $state(false);
  error = $state<string | null>(null);
  #timer: ReturnType<typeof setTimeout> | null = null;

  constructor(
    private readonly accounts: Accounts,
    /** Opens a terminal of the project with `command` typed and run. */
    private readonly terminal: (command: string) => void,
  ) {}

  /** The terminal command for `account`, or null when Ovra signs it in itself. */
  command(account: string | null): string | null {
    const state = this.accounts.state(account);
    if (state?.setup.state.state === "signed_out_in_sandbox") return null;
    return signInCommand(state?.account.config_dir ?? null);
  }

  /** Signs `account` in, then calls `goOn` once it is ready; `goOn` is fixed at the press, for the task pressed. */
  async start(account: string | null, goOn: () => void): Promise<void> {
    if (this.busy) return;
    this.busy = true;
    this.error = null;
    const id = this.accounts.state(account)?.account.id ?? account ?? "default";
    const command = this.command(account);
    if (command === null) {
      try {
        await this.accounts.signIn(id);
      } catch (err) {
        this.error = message(err);
      }
      // Stopped while it signed in: the task it was for is no longer on screen.
      if (!this.busy) return;
      this.busy = false;
      if (this.ready(account)) goOn();
      return;
    }
    this.terminal(command);
    const until = Date.now() + GIVE_UP_MS;
    const check = async (): Promise<void> => {
      this.#timer = null;
      try {
        await this.accounts.load();
      } catch {
        // A check that failed is tried again with the next one.
      }
      if (!this.busy) return;
      if (this.ready(account)) {
        this.busy = false;
        goOn();
      } else if (Date.now() >= until) {
        this.busy = false;
      } else this.#timer = setTimeout(() => void check(), CHECK_MS);
    };
    this.#timer = setTimeout(() => void check(), CHECK_MS);
  }

  /** Stops checking: the task's footer went. */
  stop(): void {
    if (this.#timer) clearTimeout(this.#timer);
    this.#timer = null;
    this.busy = false;
  }

  private ready(account: string | null): boolean {
    return this.accounts.state(account)?.setup.state.state === "ready";
  }
}

function message(err: unknown): string {
  if (err instanceof Error) return err.message;
  if (err && typeof err === "object" && "message" in err) return String((err as { message: unknown }).message);
  return String(err);
}
