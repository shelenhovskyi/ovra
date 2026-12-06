// The open project's policy, kept current from `policy.changed`. Only the
// person changes it, through `save`; the core checks every rule.

import { LADDER, newTasksLevel, outside, switchesOf } from "../access/levels";
import type { AccessLevel, CoreEvent, Policy, PolicyRule, ProjectId } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import { type Level, levelOf, switchesFor } from "./levels";

export class ProjectPolicy {
  project = $state<ProjectId | null>(null);
  /** The rules as the core keeps them; null until read. */
  rules = $state<PolicyRule[] | null>(null);
  /** Quiet mode (ADR 0015): what the sandbox contains runs without asking. */
  quiet = $state(false);
  /** With quiet mode: commands and web requests still ask. */
  askCommands = $state(false);
  /** Rules and quiet reads count without a sandbox too: the person's opt-in. */
  unsandboxed = $state(false);
  /** `Policy.saved_answers` as stored; kept through every change this class makes. */
  savedAnswers: boolean | undefined = $state(undefined);
  /** Work alone runs plain commands without a sandbox (`Policy.unsandboxed_commands`): the second press. */
  unsandboxedCommands = $state(false);
  /** New tasks get full access (`Policy.full_access`); kept through every change, set only by naming the level. */
  fullAccess = $state(false);
  /** New tasks get bypass (`Policy.bypass`, on full access); set only by naming the level. */
  bypass = $state(false);
  /** New tasks get Auto (`Policy.auto`, on full access); set only by naming the level. */
  auto = $state(false);
  /** Whether saved answers and `auto` rules count without a sandbox: absent, as `unsandboxed`. */
  savedAnswersOn = $derived(this.savedAnswers ?? this.unsandboxed);
  /** The levels a task of the project may be given here, as the core says. */
  levels = $state<AccessLevel[]>(LADDER);
  /** The core chose the level of new tasks for this computer ("Suggested on this Mac"). */
  suggested = $state(false);
  /** The access level of new tasks (ADR 0019), as the core says. */
  newTasks = $state<AccessLevel>("ask_first");
  /** The Safety level these switches make (Settings > Safety). */
  level = $derived<Level>(levelOf(this.quiet, this.askCommands));
  loading = $state(false);
  error = $state<string | null>(null);
  private latest = 0;
  private readonly off: (() => void)[];

  constructor(private readonly transport: Transport) {
    let wasOpen = false;
    this.off = [
      transport.onEvent((event) => this.apply(event)),
      transport.onStatus?.((status) => {
        if (status !== "open") return;
        // The policy may have changed while disconnected.
        if (wasOpen) void this.reload();
        wasOpen = true;
      }) ?? (() => {}),
    ];
  }

  dispose(): void {
    for (const off of this.off) off();
  }

  /** Shows `project`'s policy; null clears it. */
  async show(project: ProjectId | null): Promise<void> {
    if (project !== this.project) {
      this.rules = null;
      this.quiet = false;
      this.askCommands = false;
      this.unsandboxed = false;
      this.savedAnswers = undefined;
      this.unsandboxedCommands = false;
      this.fullAccess = false;
      this.bypass = false;
      this.auto = false;
      this.newTasks = "ask_first";
    }
    this.project = project;
    await this.reload();
  }

  async reload(): Promise<void> {
    const project = this.project;
    const mine = ++this.latest;
    if (!project) {
      this.loading = false;
      return;
    }
    this.loading = true;
    try {
      const reply = await this.transport.call({ method: "policy.get", params: { project } });
      if (mine !== this.latest) return;
      this.keep(reply.data);
    } catch (err) {
      if (mine !== this.latest) return;
      this.error = reason(err);
    } finally {
      if (mine === this.latest) this.loading = false;
    }
  }

  /**
   * Replaces the project's rules with `rules`, built from `expected`. Throws
   * the core's reason when it refuses them, and `ChangedElsewhere` after
   * reading the fresh list when the policy changed since `expected`.
   */
  async save(rules: PolicyRule[], expected: PolicyRule[]): Promise<void> {
    const now = this.switches();
    await this.replace(policy(rules, now), policy(expected, now));
  }

  /** Sets the Safety level, keeping the rules; throws as `save`. */
  async setLevel(level: Level): Promise<void> {
    const rules = this.rules;
    if (!rules) throw new Error("The policy is not read yet.");
    const now = this.switches();
    await this.replace(policy(rules, { ...now, ...switchesFor(level) }), policy(rules, now));
  }

  /**
   * Sets the level of new tasks, keeping the rules. The level is named
   * (`new_tasks`): only that sets or ends full access, and full access keeps
   * the switches as they are, the core then stores Work alone's. With
   * `unsandboxed`, also the person's yes to levels without a sandbox, and with
   * `commands` the second press for commands at Work alone. Throws as `save`.
   */
  async setNewTasks(
    level: AccessLevel,
    unsandboxed = this.unsandboxed,
    commands = this.unsandboxed && this.unsandboxedCommands,
  ): Promise<void> {
    const rules = this.rules;
    if (!rules) throw new Error("The policy is not read yet.");
    const now = this.switches();
    // Saved answers keep what they mean now: absent, they follow `unsandboxed` (ADR 0019).
    const savedAnswers = now.savedAnswers ?? now.unsandboxed;
    const full = outside(level);
    const switches = full ? {} : switchesOf(level);
    const next = policy(rules, {
      ...now,
      ...switches,
      unsandboxed,
      savedAnswers,
      commands: unsandboxed && commands,
      fullAccess: full,
      bypass: level === "bypass",
      auto: level === "auto",
    });
    await this.replace({ ...next, new_tasks: level }, policy(rules, now));
  }

  /**
   * Turns levels without a sandbox on or off (`Policy.unsandboxed`), saved
   * answers as they are; with `commands`, also the second press for commands
   * at Work alone. Off ends that press too, so a later yes never brings it
   * back unasked. Throws as `save`.
   */
  async setLevelsWithoutSandbox(on: boolean, commands = this.unsandboxed && this.unsandboxedCommands): Promise<void> {
    const rules = this.rules;
    if (!rules) throw new Error("The policy is not read yet.");
    const now = this.switches();
    const savedAnswers = now.savedAnswers ?? now.unsandboxed;
    await this.replace(
      policy(rules, { ...now, unsandboxed: on, savedAnswers, commands: on && commands }),
      policy(rules, now),
    );
  }

  /** Ends the second press for commands at Work alone; only a press under its risk sentence turns it on. */
  async stopCommandsWithoutSandbox(): Promise<void> {
    const rules = this.rules;
    if (!rules) throw new Error("The policy is not read yet.");
    const now = this.switches();
    await this.replace(policy(rules, { ...now, commands: false }), policy(rules, now));
  }

  /** Turns saved answers without a sandbox on or off (`Policy.saved_answers`); throws as `save`. */
  async setSavedAnswers(on: boolean): Promise<void> {
    const rules = this.rules;
    if (!rules) throw new Error("The policy is not read yet.");
    const now = this.switches();
    await this.replace(policy(rules, { ...now, savedAnswers: on }), policy(rules, now));
  }

  /** Turns "Also without a sandbox" on or off, keeping the rest; throws as `save`. */
  async setUnsandboxed(on: boolean): Promise<void> {
    const rules = this.rules;
    if (!rules) throw new Error("The policy is not read yet.");
    const now = this.switches();
    await this.replace(
      policy(rules, { ...now, unsandboxed: on, commands: on && now.unsandboxed && now.commands }),
      policy(rules, now),
    );
  }

  private switches(): Switches {
    return {
      quiet: this.quiet,
      askCommands: this.askCommands,
      unsandboxed: this.unsandboxed,
      savedAnswers: this.savedAnswers,
      commands: this.unsandboxedCommands,
      fullAccess: this.fullAccess,
      bypass: this.bypass,
      auto: this.auto,
    };
  }

  private async replace(next: Policy, expected: Policy): Promise<void> {
    const project = this.project;
    if (!project) throw new Error("No project is open.");
    // The reply is kept only if no read started after the request was sent:
    // that read may know of a later change.
    const mine = this.latest;
    const reply = await this.set(project, next, expected).catch(async (err: unknown) => {
      if (!(err instanceof CoreError && err.code === "conflict")) throw err;
      if (project === this.project) await this.reload();
      throw new ChangedElsewhere();
    });
    if (project !== this.project || mine !== this.latest) return;
    // A read that started earlier must not overwrite what was just kept.
    this.latest++;
    this.loading = false;
    this.keep(reply.data);
  }

  private keep(data: Policy): void {
    this.rules = data.rules;
    this.quiet = data.quiet === true;
    this.askCommands = data.ask_commands === true;
    this.unsandboxed = data.unsandboxed === true;
    this.savedAnswers = data.saved_answers;
    this.unsandboxedCommands = data.unsandboxed_commands === true;
    this.fullAccess = data.full_access === true;
    this.bypass = data.bypass === true;
    this.auto = data.auto === true;
    this.newTasks = newTasksLevel(data);
    this.levels = data.levels ?? LADDER;
    this.suggested = data.suggested === true;
    this.error = null;
  }

  private set(project: ProjectId, next: Policy, expected: Policy) {
    return this.transport.call({ method: "policy.set", params: { project, policy: next, expected } });
  }

  private apply(event: CoreEvent): void {
    if (event.type === "policy.changed" && event.data.project === this.project) void this.reload();
  }
}

type Switches = {
  quiet: boolean;
  askCommands: boolean;
  unsandboxed: boolean;
  savedAnswers: boolean | undefined;
  /** `Policy.unsandboxed_commands`. */
  commands: boolean;
  /** `Policy.full_access`: sent as stored, so `expected` matches; only `new_tasks` changes it. */
  fullAccess: boolean;
  /** `Policy.bypass`, sent as stored as `fullAccess` is. */
  bypass: boolean;
  /** `Policy.auto`, sent as stored as `fullAccess` is. */
  auto: boolean;
};

/** A policy as the core keeps it: each switch only when on. */
function policy(rules: PolicyRule[], on: Switches): Policy {
  return {
    rules,
    ...(on.quiet ? { quiet: true } : {}),
    ...(on.askCommands ? { ask_commands: true } : {}),
    ...(on.unsandboxed ? { unsandboxed: true } : {}),
    ...(on.savedAnswers === undefined ? {} : { saved_answers: on.savedAnswers }),
    ...(on.commands ? { unsandboxed_commands: true } : {}),
    ...(on.fullAccess ? { full_access: true } : {}),
    ...(on.bypass ? { bypass: true } : {}),
    ...(on.auto ? { auto: true } : {}),
  };
}

/** A change built from an older policy; the fresh one is read already. */
export class ChangedElsewhere extends Error {
  constructor() {
    super("The policy changed elsewhere in the meantime. The list now shows it; check it and try again.");
  }
}

/** The core's own words for a refusal, without the error code. */
export function reason(err: unknown): string {
  if (err instanceof CoreError) return err.error.message;
  return err instanceof Error ? err.message : String(err);
}
