// Test-only fake of the core's `policy.*`: keeps each project's rules, refuses
// what a test tells it to with `bad_request`, refuses a `policy.set` built
// from an older policy with `conflict`, can hold a reply back, and lets a
// test push `policy.changed` and connection changes.

import { levelOfSwitches, switchesOf } from "../access/levels";
import type { CoreEvent, PolicyRule, Request, ResponseFor } from "../lib/protocol";
import { type ConnectionStatus, CoreError, type Transport } from "../lib/transport";

export class FakePolicyCore implements Transport {
  calls: Request[] = [];
  rules = new Map<string, PolicyRule[]>();
  /** Projects with quiet mode on. */
  quiet = new Set<string>();
  /** Projects whose quiet mode still asks before commands. */
  askCommands = new Set<string>();
  unsandboxed = new Set<string>();
  /** `saved_answers` as stored; absent projects have none. */
  savedAnswers = new Map<string, boolean>();
  /** Projects with the second press for commands at Work alone (`unsandboxed_commands`). */
  unsandboxedCommands = new Set<string>();
  /** Projects whose new tasks get full access (`full_access`, on Work alone's switches). */
  fullAccess = new Set<string>();
  /** Projects whose new tasks get bypass (`bypass`, with `full_access`). */
  bypass = new Set<string>();
  /** Projects whose new tasks get Auto (`auto`, with `full_access`). */
  auto = new Set<string>();
  /** Projects whose level of new tasks the core suggested (`Policy.suggested`). */
  suggested = new Set<string>();
  /** A `policy.set` with a rule whose tool is named here is refused with the message. */
  refuse = new Map<string, string>();
  /** A `policy.get` fails with this message. */
  readFails: string | null = null;
  /** Replies to calls of this method wait until `release` is called. */
  hold: Request["method"] | null = null;
  private held: (() => void)[] = [];
  private listeners = new Set<(event: CoreEvent) => void>();
  private statusListeners = new Set<(status: ConnectionStatus) => void>();

  async call<R extends Request>(request: R): Promise<ResponseFor<R>> {
    this.calls.push(request);
    // The core answers from the state it had when the request arrived.
    const reply = this.answer(request);
    if (request.method === this.hold) await new Promise<void>((resolve) => this.held.push(resolve));
    return reply();
  }

  /** Lets the held replies through. */
  release(): void {
    for (const resolve of this.held.splice(0)) resolve();
  }

  onEvent(listener: (event: CoreEvent) => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  onStatus(listener: (status: ConnectionStatus) => void): () => void {
    this.statusListeners.add(listener);
    return () => this.statusListeners.delete(listener);
  }

  emit(event: CoreEvent): void {
    for (const listener of this.listeners) listener(event);
  }

  setStatus(status: ConnectionStatus): void {
    for (const listener of this.statusListeners) listener(status);
  }

  private answer<R extends Request>(request: R): () => ResponseFor<R> {
    switch (request.method) {
      case "policy.get": {
        if (this.readFails) return fail({ code: "unavailable", message: this.readFails });
        const { project } = request.params;
        const rules = this.reply(this.rules.get(project) ?? [], {
          quiet: this.quiet.has(project),
          ask_commands: this.askCommands.has(project),
          unsandboxed: this.unsandboxed.has(project),
          saved_answers: this.savedAnswers.get(project),
          unsandboxed_commands: this.unsandboxedCommands.has(project),
          full_access: this.fullAccess.has(project),
          bypass: this.bypass.has(project),
          auto: this.auto.has(project),
        });
        if (this.suggested.has(project)) Object.assign(rules.data, { suggested: true });
        return () => rules as ResponseFor<R>;
      }
      case "policy.set": {
        const { project, expected } = request.params;
        let policy = request.params.policy;
        for (const rule of policy.rules) {
          const message = this.refuse.get(rule.tool);
          if (message) return fail({ code: "bad_request", message });
        }
        const stored = this.rules.get(project) ?? [];
        const changed = JSON.stringify(expected?.rules) !== JSON.stringify(stored);
        const switches =
          (expected?.quiet === true) !== this.quiet.has(project) ||
          (expected?.ask_commands === true) !== this.askCommands.has(project) ||
          (expected?.unsandboxed === true) !== this.unsandboxed.has(project) ||
          expected?.saved_answers !== this.savedAnswers.get(project) ||
          (expected?.unsandboxed_commands === true) !== this.unsandboxedCommands.has(project) ||
          (expected?.full_access === true) !== this.fullAccess.has(project) ||
          (expected?.bypass === true) !== this.bypass.has(project) ||
          (expected?.auto === true) !== this.auto.has(project);
        if (expected && (changed || switches)) {
          return fail({ code: "conflict", message: "the policy changed since this change was built" });
        }
        // As the core (`access::kept`): a `full_access` sent is ignored; only a named level sets it.
        const was = this.fullAccess.has(project);
        const wasBypass = was && this.bypass.has(project);
        const wasAuto = was && !wasBypass && this.auto.has(project);
        const before = wasBypass
          ? "bypass"
          : wasAuto
            ? "auto"
            : was
              ? "full_access"
              : levelOfSwitches(this.quiet.has(project), this.askCommands.has(project));
        const sent = levelOfSwitches(policy.quiet === true, policy.ask_commands === true);
        const switched =
          (policy.quiet === true) !== this.quiet.has(project) ||
          (policy.ask_commands === true) !== this.askCommands.has(project);
        let full = was && !switched;
        let bypass = wasBypass && full;
        let auto = wasAuto && full;
        const wanted = policy.new_tasks;
        if (wanted === before) {
          full = was;
          bypass = wasBypass;
          auto = wasAuto;
        } else if (wanted !== undefined) {
          if (switched && sent !== wanted) {
            return fail({ code: "bad_request", message: "new_tasks and the switches name different levels" });
          }
          const apart = wanted === "full_access" || wanted === "bypass" || wanted === "auto";
          const { quiet, askCommands } = switchesOf(apart ? "work_alone" : wanted);
          policy = { ...policy, quiet: quiet ? true : undefined, ask_commands: askCommands ? true : undefined };
          full = apart;
          bypass = wanted === "bypass";
          auto = wanted === "auto";
        }
        policy = {
          ...policy,
          full_access: full ? true : undefined,
          bypass: bypass ? true : undefined,
          auto: auto ? true : undefined,
        };
        this.rules.set(project, policy.rules);
        if (policy.quiet) this.quiet.add(project);
        else this.quiet.delete(project);
        if (policy.ask_commands) this.askCommands.add(project);
        else this.askCommands.delete(project);
        if (policy.unsandboxed) this.unsandboxed.add(project);
        else this.unsandboxed.delete(project);
        if (policy.unsandboxed_commands) this.unsandboxedCommands.add(project);
        else this.unsandboxedCommands.delete(project);
        if (policy.saved_answers === undefined) this.savedAnswers.delete(project);
        else this.savedAnswers.set(project, policy.saved_answers);
        if (full) this.fullAccess.add(project);
        else this.fullAccess.delete(project);
        if (bypass) this.bypass.add(project);
        else this.bypass.delete(project);
        if (auto) this.auto.add(project);
        else this.auto.delete(project);
        this.emit({ type: "policy.changed", data: { project } });
        return () => this.reply(policy.rules, policy) as ResponseFor<R>;
      }
      default:
        return fail({ code: "internal", message: `unexpected ${request.method}` });
    }
  }

  private reply(
    rules: PolicyRule[],
    on: {
      quiet?: boolean;
      ask_commands?: boolean;
      unsandboxed?: boolean;
      saved_answers?: boolean;
      unsandboxed_commands?: boolean;
      full_access?: boolean;
      bypass?: boolean;
      auto?: boolean;
    },
  ) {
    return {
      type: "policy.policy",
      data: {
        rules: [...rules],
        ...(on.quiet ? { quiet: true } : {}),
        ...(on.ask_commands ? { ask_commands: true } : {}),
        ...(on.unsandboxed ? { unsandboxed: true } : {}),
        ...(on.saved_answers === undefined ? {} : { saved_answers: on.saved_answers }),
        ...(on.unsandboxed_commands ? { unsandboxed_commands: true } : {}),
        ...(on.full_access ? { full_access: true } : {}),
        ...(on.bypass ? { bypass: true } : {}),
        ...(on.auto ? { auto: true } : {}),
      },
    };
  }
}

function fail(error: ConstructorParameters<typeof CoreError>[0]): () => never {
  return () => {
    throw new CoreError(error);
  };
}
