// Claude accounts: Claude Code configuration folders with their own sign-in
// (personal, work, ...). One instance per transport, shared by the setup
// card and the account picker of the start form (`claudeAccounts(transport)`).

import type { Account, AccountState, AccountsOverview, ProjectId } from "../../lib/protocol";
import type { Transport } from "../../lib/transport";

/** The id of the account that runs claude as the user set it up. */
export const DEFAULT_ACCOUNT = "default";

export class Accounts {
  overview = $state<AccountsOverview | null>(null);
  /** The project `overview.project_account` belongs to. */
  private project: ProjectId | null = null;
  private pending: { project: ProjectId | null; done: Promise<void> } | null = null;
  /** The project asked for last: a load without one checks it again. */
  private wanted: ProjectId | null = null;
  /** Counts loads: only the latest one asked for is kept, so a slow answer for another project cannot win. */
  private asked = 0;

  constructor(private readonly transport: Transport) {}

  get list(): AccountState[] {
    return this.overview?.accounts ?? [];
  }

  /** The id a new session of the loaded project starts with: its own, else every project's default. */
  get projectAccount(): string {
    return this.overview?.project_account ?? this.defaultAccount;
  }

  /** The id every project starts with unless it has its own. */
  get defaultAccount(): string {
    return this.overview?.default_account ?? DEFAULT_ACCOUNT;
  }

  /**
   * The account a new session should start with: the project's, unless it
   * is known to be signed out and another one is signed in.
   */
  get preferred(): string {
    const own = this.projectAccount;
    if (!this.signedOut(own)) return own;
    return this.signedIn?.account.id ?? own;
  }

  /**
   * What Ovra offers when `id` (null: the default account) is signed out,
   * everywhere it says so (the new-task box, a task's card): signing that
   * account back in first, since the person chose it, and only then another
   * account that is signed in, to go on with that one instead.
   */
  signedOutOffer(id: string | null): { signIn: string; instead: AccountState | undefined } | null {
    if (!this.signedOut(id)) return null;
    return { signIn: id ?? DEFAULT_ACCOUNT, instead: this.insteadOf(id) };
  }

  /** A signed-in account other than `id` (null: the default account), to go on with instead. */
  insteadOf(id: string | null): AccountState | undefined {
    const ready = this.signedIn;
    return ready && ready.account.id !== (id ?? DEFAULT_ACCOUNT) ? ready : undefined;
  }

  /** The first account that is signed in and ready. */
  get signedIn(): AccountState | undefined {
    return this.list.find((s) => s.setup.state.state === "ready");
  }

  /** Whether `id` (null: the default account) is known to be signed out. */
  signedOut(id: string | null): boolean {
    const state = this.state(id)?.setup.state.state;
    return state === "signed_out" || state === "signed_out_in_sandbox";
  }

  /** The account by id; null is the default account. */
  state(id: string | null): AccountState | undefined {
    const wanted = id ?? DEFAULT_ACCOUNT;
    return this.list.find((s) => s.account.id === wanted);
  }

  /** Checks every account; `project`'s account comes with it. */
  async load(project: ProjectId | null = this.wanted): Promise<void> {
    const asked = ++this.asked;
    this.wanted = project;
    const { data } = await this.transport.call({ method: "agents.accounts", params: { project } });
    if (asked !== this.asked) return;
    this.project = project;
    this.overview = data;
  }

  /** Loads for `project` unless that is loaded or loading already: the
   * setup card and the start form both ask, and each check runs claude.
   * Resolves when the latest load is answered, which may be another project's. */
  ensure(project: ProjectId | null): Promise<void> {
    if (this.pending?.project === project) return this.pending.done;
    if (!this.pending && this.overview && this.project === project) return Promise.resolve();
    const done = this.load(project).finally(() => {
      if (this.pending?.done === done) this.pending = null;
    });
    this.pending = { project, done };
    return done;
  }

  /** Adds (`id: ""`) or changes an account, then checks them again. */
  async save(account: Account): Promise<void> {
    await this.transport.call({ method: "agents.save_account", params: { account } });
    await this.load();
  }

  /** Signs `id` in for the sandbox: claude opens the browser, and this waits until it ends. Then checks every account again. */
  async signIn(id: string): Promise<void> {
    await this.transport.call({ method: "agents.sign_in", params: { account: id } });
    await this.load();
  }

  async remove(id: string): Promise<void> {
    await this.transport.call({ method: "agents.remove_account", params: { id } });
    await this.load();
  }

  /**
   * Makes `id` the account every project starts with, and `project`'s too:
   * an account the project kept for itself would hide the choice there.
   * The built-in account is sent by its id: choosing it is a choice too,
   * which a later pick in one project does not replace.
   */
  async makeDefault(id: string, project: ProjectId | null): Promise<void> {
    await this.transport.call({ method: "agents.set_default_account", params: { account: id } });
    if (project)
      await this.transport.call({ method: "agents.set_project_account", params: { project, account: null } });
    await this.load(project ?? this.wanted);
  }

  /** Makes `id` the account `project`'s own sessions start with, over the default. */
  async setProject(project: ProjectId, id: string): Promise<void> {
    await this.transport.call({ method: "agents.set_project_account", params: { project, account: id } });
    // A load for this project still on its way may have been answered before the change: ask again.
    if (this.pending?.project === project) await this.load(project);
    else if (this.overview && this.project === project) this.overview = { ...this.overview, project_account: id };
  }

  /** Whether `id` is known to be the account `project`'s sessions start with: loaded for that project, not another's. */
  isProjects(project: ProjectId, id: string): boolean {
    return this.overview !== null && this.project === project && this.wanted === project && this.projectAccount === id;
  }

  /** The account's name; `null` is the default account. */
  name(id: string | null): string {
    const wanted = id ?? DEFAULT_ACCOUNT;
    return this.list.find((a) => a.account.id === wanted)?.account.name ?? (id ? "a removed account" : "Default");
  }
}

const instances = new WeakMap<Transport, Accounts>();

export function claudeAccounts(transport: Transport): Accounts {
  let accounts = instances.get(transport);
  if (!accounts) {
    accounts = new Accounts(transport);
    instances.set(transport, accounts);
  }
  return accounts;
}
