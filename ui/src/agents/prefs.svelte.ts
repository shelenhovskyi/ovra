// The person's agents preferences, kept in the page's storage so they
// survive a reload. Storage errors only mean a choice lasts until the
// window closes. Settings > Agents changes them.

import { AUTO, type LevelRule, ruleFrom } from "../levels/rule";

const KEY = "ovra.agents.prefs";

/** A task text the person saved to start from again (`docs/specs/task-commands.md`). */
export type Template = { id: string; name: string; text: string };

/** How many templates are kept, and how long a name may be. */
export const MAX_TEMPLATES = 50;
export const MAX_TEMPLATE_NAME = 60;

function templatesFrom(stored: unknown): Template[] {
  if (!Array.isArray(stored)) return [];
  return stored
    .filter(
      (t): t is Template =>
        typeof t === "object" &&
        t !== null &&
        typeof t.id === "string" &&
        typeof t.name === "string" &&
        typeof t.text === "string",
    )
    .map((t) => ({ id: t.id, name: t.name, text: t.text }))
    .slice(0, MAX_TEMPLATES);
}

type Store = Pick<Storage, "getItem" | "setItem">;

/** How long a finished task stays on the board, in hours; 0 never archives it for its age. */
export const ARCHIVE_AFTER_HOURS = [0, 1, 24, 168] as const;
/** How many finished tasks the board keeps; 0 keeps them all. */
export const FINISHED_KEEP = [0, 10, 20, 50] as const;

function choice(stored: unknown, from: readonly number[], fallback: number): number {
  return typeof stored === "number" && from.includes(stored) ? stored : fallback;
}

/** Where a task's agent opens from the list or a link: beside its task in the side, or in the centre. */
export type AgentsOpen = "beside" | "middle";

export class AgentPrefs {
  #showResources = $state(false);
  #contextMeter = $state(false);
  #planLimits = $state(false);
  #attempts = $state(false);
  #levelRule = $state<LevelRule>(AUTO);
  #templates = $state<Template[]>([]);
  #planFirst = $state(false);
  #multiRepo = $state(false);
  #showPassport = $state(false);
  #doneSound = $state(false);
  #frameRate = $state(false);
  #webInspector = $state(false);
  #archiveAfterHours = $state(24);
  #finishedKeep = $state(20);
  #agentsOpen = $state<AgentsOpen>("beside");

  constructor(private readonly storage: Store | null) {
    try {
      const stored: unknown = JSON.parse(storage?.getItem(KEY) ?? "null");
      if (typeof stored === "object" && stored !== null) {
        if ("showResources" in stored) this.#showResources = stored.showResources === true;
        // It began as part of resource usage: whoever had that on keeps seeing it.
        this.#contextMeter = "contextMeter" in stored ? stored.contextMeter === true : this.#showResources;
        if ("planLimits" in stored) this.#planLimits = stored.planLimits === true;
        if ("attempts" in stored) this.#attempts = stored.attempts === true;
        if ("levelRule" in stored) this.#levelRule = ruleFrom(stored.levelRule);
        if ("templates" in stored) this.#templates = templatesFrom(stored.templates);
        if ("planFirst" in stored) this.#planFirst = stored.planFirst === true;
        if ("multiRepo" in stored) this.#multiRepo = stored.multiRepo === true;
        if ("showPassport" in stored) this.#showPassport = stored.showPassport === true;
        if ("doneSound" in stored) this.#doneSound = stored.doneSound === true;
        if ("frameRate" in stored) this.#frameRate = stored.frameRate === true;
        if ("webInspector" in stored) this.#webInspector = stored.webInspector === true;
        if ("archiveAfterHours" in stored)
          this.#archiveAfterHours = choice(stored.archiveAfterHours, ARCHIVE_AFTER_HOURS, 24);
        if ("finishedKeep" in stored) this.#finishedKeep = choice(stored.finishedKeep, FINISHED_KEEP, 20);
        if ("agentsOpen" in stored) this.#agentsOpen = stored.agentsOpen === "middle" ? "middle" : "beside";
      }
    } catch {
      // Nothing kept, or unreadable: the defaults.
    }
  }

  /** Whether each agent's row shows its memory and CPU. Off by default: it distracts. */
  get showResources(): boolean {
    return this.#showResources;
  }

  set showResources(on: boolean) {
    this.#showResources = on;
    this.save();
  }

  /** Whether a Claude task's reply box shows how full its context is, as a ring. Off by default. */
  get contextMeter(): boolean {
    return this.#contextMeter;
  }

  set contextMeter(on: boolean) {
    this.#contextMeter = on;
    this.save();
  }

  /** Whether Ovra says how much of the plan's usage windows is used. Off by default. */
  get planLimits(): boolean {
    return this.#planLimits;
  }

  set planLimits(on: boolean) {
    this.#planLimits = on;
    this.save();
  }

  /**
   * Whether the task form offers several attempts at one task, each agent in
   * its own copy (`docs/specs/attempts.md`). Off by default: most tasks need one.
   */
  get attempts(): boolean {
    return this.#attempts;
  }

  set attempts(on: boolean) {
    this.#attempts = on;
    this.save();
  }

  /** How new Claude tasks choose a model and effort (docs/specs/model-effort.md); Auto by default. */
  get levelRule(): LevelRule {
    return this.#levelRule;
  }

  set levelRule(rule: LevelRule) {
    this.#levelRule = rule;
    this.save();
  }

  /** The person's task templates, in the order they were added. */
  get templates(): readonly Template[] {
    return this.#templates;
  }

  /** Adds a template; null when the list is full. */
  addTemplate(name: string, text: string): Template | null {
    if (this.#templates.length >= MAX_TEMPLATES) return null;
    // Only told apart within the list: no need for crypto.randomUUID, which needs a secure page.
    const template = {
      id: `t${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`,
      name: name.trim().slice(0, MAX_TEMPLATE_NAME),
      text,
    };
    this.#templates = [...this.#templates, template];
    this.save();
    return template;
  }

  updateTemplate(id: string, name: string, text: string): void {
    this.#templates = this.#templates.map((t) =>
      t.id === id ? { id, name: name.trim().slice(0, MAX_TEMPLATE_NAME), text } : t,
    );
    this.save();
  }

  removeTemplate(id: string): void {
    this.#templates = this.#templates.filter((t) => t.id !== id);
    this.save();
  }

  /**
   * Whether the task form offers "Plan first": the agent proposes a plan and
   * changes no file until the person approves it (`docs/specs/plan-first.md`).
   * Off by default: a secondary choice.
   */
  get planFirst(): boolean {
    return this.#planFirst;
  }

  set planFirst(on: boolean) {
    this.#planFirst = on;
    this.save();
  }

  /**
   * Whether the task form offers "Also change" other repositories, each in
   * its own copy (`docs/specs/multi-repo.md`). Off by default: most tasks need one.
   */
  get multiRepo(): boolean {
    return this.#multiRepo;
  }

  set multiRepo(on: boolean) {
    this.#multiRepo = on;
    this.save();
  }

  /**
   * Whether a task's Details show what its process ran with: agent version,
   * model, rule files, MCP servers. Off by default: most people never need it.
   */
  get showPassport(): boolean {
    return this.#showPassport;
  }

  set showPassport(on: boolean) {
    this.#showPassport = on;
    this.save();
  }

  /** Whether a short sound plays when a task is done. Off by default: sounds distract. */
  get doneSound(): boolean {
    return this.#doneSound;
  }

  set doneSound(on: boolean) {
    this.#doneSound = on;
    this.save();
  }

  /**
   * Whether a corner of the window shows its frame rate and slowest frame,
   * for checking smoothness where the app has no Web Inspector. Off by default.
   */
  get frameRate(): boolean {
    return this.#frameRate;
  }

  set frameRate(on: boolean) {
    this.#frameRate = on;
    this.save();
  }

  /** Whether the app window has its Web Inspector (`Transport.setDevtools`). Off by default. */
  get webInspector(): boolean {
    return this.#webInspector;
  }

  set webInspector(on: boolean) {
    this.#webInspector = on;
    this.save();
  }

  /**
   * After how many hours a finished task goes to Earlier tasks on its own;
   * 0 never. A day by default: the board shows what ended today.
   */
  get archiveAfterHours(): number {
    return this.#archiveAfterHours;
  }

  set archiveAfterHours(hours: number) {
    this.#archiveAfterHours = choice(hours, ARCHIVE_AFTER_HOURS, 24);
    this.save();
  }

  /** How many finished tasks the board keeps before the oldest go to Earlier tasks; 0 keeps all. */
  get finishedKeep(): number {
    return this.#finishedKeep;
  }

  set finishedKeep(count: number) {
    this.#finishedKeep = choice(count, FINISHED_KEEP, 20);
    this.save();
  }

  /**
   * Where a task's agent opens (owner, 2026-12-08): beside its task, on the
   * side's Agents tab with the task in the centre (the default), or in the
   * centre in place of the task. The task's menu in the list switches it.
   */
  get agentsOpen(): AgentsOpen {
    return this.#agentsOpen;
  }

  set agentsOpen(where: AgentsOpen) {
    this.#agentsOpen = where;
    this.save();
  }

  private save(): void {
    try {
      this.storage?.setItem(
        KEY,
        JSON.stringify({
          showResources: this.#showResources,
          contextMeter: this.#contextMeter,
          planLimits: this.#planLimits,
          attempts: this.#attempts,
          levelRule: this.#levelRule,
          templates: this.#templates,
          planFirst: this.#planFirst,
          multiRepo: this.#multiRepo,
          showPassport: this.#showPassport,
          doneSound: this.#doneSound,
          frameRate: this.#frameRate,
          webInspector: this.#webInspector,
          archiveAfterHours: this.#archiveAfterHours,
          finishedKeep: this.#finishedKeep,
          agentsOpen: this.#agentsOpen,
        }),
      );
    } catch {
      // Quota or disabled storage: the choice lasts as long as the page.
    }
  }
}

function localStorageOrNull(): Store | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

/** The person's agents preferences; read and assign the fields directly. */
export const agentPrefs = new AgentPrefs(localStorageOrNull());
