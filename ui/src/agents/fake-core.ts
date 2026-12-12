// Test-only fake of the core's agents and permissions: records calls, answers
// them like the core and lets a test push events.

import { claudeCall } from "../approvals/claude-calls";
import { isNews } from "../coordinator/news";
import type {
  AccountState,
  AccountsOverview,
  AgentCapacity,
  AgentKind,
  AgentMessage,
  AgentSetup,
  AgentStatus,
  BackgroundJob,
  BoardEntry,
  BranchPr,
  CatalogItem,
  Checkpoint,
  ContextWarning,
  CoordinatorEntry,
  CoreEvent,
  Decides,
  FileChange,
  Group,
  Issue,
  LaterItem,
  Leftover,
  Note,
  PermissionRequest,
  Plan,
  Policy,
  Project,
  ProjectAgentConfig,
  ProjectId,
  ProviderInfo,
  Request,
  ResponseFor,
  ReviewItem,
  RunEnd,
  RunInfo,
  RunsAt,
  Said,
  SandboxReport,
  SessionId,
  SessionInfo,
  SetupReport,
  Task,
  TaskId,
  TaskPullRequest,
  Setup as TeamSetup,
  TerminalConversation,
} from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";

/** Where a `!` run belongs, as the core keys it. */
function atOf(run: RunsAt): RunsAt {
  return "session" in run ? { session: run.session } : { project: run.project };
}

function sameAt(a: RunsAt, b: RunsAt): boolean {
  return "session" in a ? "session" in b && a.session === b.session : "project" in b && a.project === b.project;
}

const mapped = (message: AgentMessage): AgentMessage =>
  message.kind === "tool_use" && !message.call
    ? { ...message, call: claudeCall(message.name, message.input) }
    : message;

export class FakeAgentCore implements Transport {
  calls: Request[] = [];
  sessions: SessionInfo[] = [];
  transcripts = new Map<SessionId, AgentMessage[]>();
  pending: PermissionRequest[] = [];
  /** Tasks `orchestration.start` made; a test adds their workers. */
  tasks: Task[] = [];
  /** What `orchestration.leftovers` answers; `orchestration.remove_leftover` takes one out. */
  leftovers: Leftover[] = [];
  /** Each task's board; `board.post` and `board.answer` add the person's entries. */
  boards = new Map<string, BoardEntry[]>();
  /** Each project's own network list (`netproxy.*`). */
  readonly sites = new Map<ProjectId, { host: string; port?: number }[]>();
  /** Each project's policy, as `policy.set` left it. */
  readonly policies = new Map<ProjectId, Policy>();
  /** `board.set_take_recommended`: Ovra takes an unanswered question's recommendation after 30 minutes. */
  takeRecommended = false;
  /** `review.set_auto_keep`: Ovra keeps a finished task's changes itself (docs/specs/auto-keep.md). */
  autoKeep = true;
  /** Each project's Coordinator conversation; `orchestration.start` with `from_coordinator` adds to it. */
  /** Each project's `coordinator.set_decides`; absent is "balanced". */
  readonly decides = new Map<ProjectId, Decides>();
  /** "hold": `coordinator.send` writes the person's line and answers nothing, as while the Coordinator thinks. */
  answers: "answer" | "hold" = "answer";
  coordinator = new Map<ProjectId, { entries: CoordinatorEntry[]; read: number; answering?: number[] }>();
  /** Each project's Coordinator notes, oldest first; "Remember ..." sent to the Coordinator adds one. */
  readonly notes = new Map<ProjectId, Note[]>();
  private notesMade = 0;
  /** What each project keeps for later, in order (docs/specs/later.md). */
  readonly later = new Map<ProjectId, LaterItem[]>();
  private laterMade = 0;
  private laterDropped: { project: ProjectId; at: number; item: LaterItem }[] = [];
  /** Each project's plan; `coordinator.set_plan` turns it on and off. */
  readonly plans = new Map<ProjectId, Plan>();
  /** What `coordinator.history` says of when the person last read each project's conversation. */
  readonly readAt = new Map<ProjectId, number>();
  /** What `review.list` answers, newest first. */
  reviews: ReviewItem[] = [];
  /** Each task's pull request as `pr.task` shows it. */
  readonly taskPrs = new Map<TaskId, TaskPullRequest>();
  /** What `review.last_step` answers, by item. */
  lastSteps = new Map<string, FileChange[]>();
  /** What `projects.list` answers. */
  projects: Project[] = [{ id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false }];
  /** The person's groups of projects (`projects.groups`). */
  groups: Group[] = [];
  /** What `agents.setup` answers; `agents.set_path` records the path in it. */
  setup: AgentSetup = {
    path: null,
    executable: "/usr/bin/claude",
    version: "2.1.331",
    state: { state: "ready" },
    billing: { kind: "subscription" },
    api_key_in_env: false,
  };
  /** `agents.sign_in` fails with this message; otherwise it makes the account (and `setup` for the default one) ready. */
  signInFails: string | null = null;
  /** What `setup.check` answers; `null`: it fails. */
  setupReport: SetupReport | null = null;
  /** What `agents.setup` answers for a provider other than Claude, when set. */
  setups: Partial<Record<AgentKind, AgentSetup>> = {};
  /** The last id `agents.queue` gave. */
  private queued = 0;
  /** How `agents.aside` answers a side question. */
  asideAnswer: (question: string) => Promise<string> = async (question) => `Aside: ${question}`;
  /** What `agents.providers` answers. */
  providers: ProviderInfo[] = [
    {
      id: "claude",
      name: "Claude",
      capabilities: {
        approvals: true,
        enforced_policy: true,
        ide_tools: true,
        read_only_role: true,
        resume: true,
        fork: true,
        interrupt: true,
        text_deltas: true,
        subagents: true,
        usage: true,
        cost: true,
        billing: true,
        accounts: true,
        images: true,
      },
    },
  ];
  /** The accounts `agents.accounts` reports; the default one first. */
  accounts: AccountState[] = [
    {
      account: { provider: "claude", id: "default", name: "Default", config_dir: null },
      setup: { ...this.setup },
    },
  ];
  /** Folders `agents.accounts` reports as found. */
  found: string[] = [];
  projectAccounts = new Map<ProjectId, string>();
  defaultAccount: string | null = null;
  /** What `agents.project_config` reports as current. */
  config: ProjectAgentConfig = { fingerprint: "f0", items: [] };
  /** What the user trusted, per project. */
  trustedConfig = new Map<ProjectId, ProjectAgentConfig>();
  /** What `agents.capacity` answers. */
  capacity: AgentCapacity = { working: 0, limit: 3, queued: 0, research_working: 0, research_limit: 2, waiting: [] };
  /** Files `fs.create` made and `fs.write_file` wrote, by path. */
  files = new Map<string, string>();
  /** Sessions `agents.stop` was called for, in order. */
  stopped: SessionId[] = [];
  /** `git.status` answers that the project is not a git repository. */
  noRepo = false;
  /** The project's files, for the @ menu (`fs.list_files`). */
  listed: string[] = [];
  /** What `catalog.list` answers: the project's commands and skills for the `/` menu. */
  catalog: CatalogItem[] = [];
  /** The repository's open issues (`pr.issues`, `pr.issue`). */
  issues: Issue[] = [];
  /** What `pr.branch_checks` answers; `pr.check_log` reads its failed runs' logs from `logs`. */
  branchPr: BranchPr | null = null;
  logs = new Map<number, string>();
  /** What `context.check` answers for an item's path or text. */
  contextNotes = new Map<string, ContextWarning>();
  /** What `agents.checkpoints` answers. */
  checkpoints: Checkpoint[] = [];
  /** What `agents.go_back` and `agents.undo_go_back` report. */
  wentBack: { restored: string[]; conflicts: string[] } = { restored: [], conflicts: [] };
  /** The person's `!` commands: `shell.run` starts one running, `finishRun` ends it. */
  runs: RunInfo[] = [];
  /** Makes the next call of this method fail with this error. */
  failNext = new Map<Request["method"], CoreError>();
  /** How each project's Coordinator works (`team.*`); one for every project here. */
  team: TeamSetup = { templates: [], steps: {}, pace: "standard", computer: "balanced" };
  /** The person's own conversations from a terminal, by project (`agents.from_terminal`). */
  fromTerminal = new Map<ProjectId, TerminalConversation[]>();
  /** What each session has written of its current message (`agents.watch_text`). */
  readonly written = new Map<SessionId, { text: string; seq: number }>();
  private listeners = new Set<(event: CoreEvent) => void>();

  async call<R extends Request>(request: R): Promise<ResponseFor<R>> {
    this.calls.push(request);
    const failure = this.failNext.get(request.method);
    if (failure) {
      this.failNext.delete(request.method);
      throw failure;
    }
    return this.answer(request) as ResponseFor<R>;
  }

  onEvent(listener: (event: CoreEvent) => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  /** Adds a line to `project`'s Coordinator conversation, as the core does, and says so. */
  say(project: ProjectId, said: Said): CoordinatorEntry {
    const log = this.coordinator.get(project) ?? { entries: [], read: 0 };
    this.coordinator.set(project, log);
    const entry = { id: (log.entries.at(-1)?.id ?? 0) + 1, at_ms: 0, ...said } as CoordinatorEntry;
    log.entries.push(entry);
    const answering = (log.answering ?? []).filter((id) => !("reply_to" in said) || id !== said.reply_to);
    log.answering = answering;
    this.emit({
      type: "coordinator.message",
      data: { project, entry, unread: this.unread(project), ...(answering.length > 0 ? { answering } : {}) },
    });
    return entry;
  }

  /** The Coordinator keeps `text` as a note while answering line `from`, as the core does on `REMEMBER`. */
  remember(project: ProjectId, text: string, from?: number, kind: Note["kind"] = "preference"): Note {
    const notes = this.notes.get(project) ?? [];
    const id = ++this.notesMade;
    const line = this.say(project, { kind: "remembered", note: id, text });
    const note: Note = {
      id,
      kind,
      text,
      at_ms: 0,
      line: line.id,
      ...(from === undefined ? {} : { from }),
    };
    this.notes.set(project, [...notes, note]);
    this.emitNotes(project);
    return note;
  }

  /** Keeps `title` for later in `project`, as `coordinator.later_add` or an agent would. */
  keepLater(project: ProjectId, title: string, note?: string, from: LaterItem["from"] = { kind: "you" }): LaterItem {
    this.laterMade += 1;
    const item: LaterItem = { id: this.laterMade, title: title.trim(), from, at_ms: 0 };
    if (note?.trim()) item.note = note.trim();
    this.later.set(project, [...(this.later.get(project) ?? []), item]);
    this.emitLater(project);
    return item;
  }

  private emitLater(project: ProjectId): void {
    this.emit({ type: "coordinator.later", data: { project, items: [...(this.later.get(project) ?? [])] } });
  }

  private emitNotes(project: ProjectId): void {
    const notes = [...(this.notes.get(project) ?? [])].reverse();
    this.emit({ type: "coordinator.notes", data: { project, notes } });
  }

  private unread(project: ProjectId): number {
    const log = this.coordinator.get(project);
    return log ? log.entries.filter((e) => e.id > log.read && isNews(e)).length : 0;
  }

  /** Ends run `id` with `end`, after it printed `lines`. */
  finishRun(id: number, end: RunEnd, lines: string[] = [], ms = 420): void {
    const run = this.runs.find((r) => r.id === id);
    if (!run || run.state.state !== "running") return;
    if (lines.length > 0)
      this.emit({
        type: "shell.output",
        data: { ...atOf(run), run: id, lines },
      });
    run.lines = [...run.lines, ...lines];
    run.state = { state: "ended", end, ms };
    this.emit({ type: "shell.changed", data: { ...run } });
  }

  private taskPr(task: TaskId): TaskPullRequest {
    const pr = this.taskPrs.get(task);
    if (!pr) throw new CoreError({ code: "conflict", message: "this task has no pull request" });
    return pr;
  }

  /** A task's pull request changed, as the core says it. */
  prChanged(): void {
    this.emit({ type: "pr.changed", data: { project: "p1", id: "r1" } });
  }

  emit(event: CoreEvent): void {
    for (const listener of this.listeners) listener(event);
  }

  /** Calls of one method, e.g. every `permissions.answer`. */
  sent<M extends Request["method"]>(method: M): Extract<Request, { method: M }>[] {
    return this.calls.filter((c): c is Extract<Request, { method: M }> => c.method === method);
  }

  status(session: SessionId, status: AgentStatus): void {
    const info = this.sessions.find((s) => s.id === session);
    if (info) info.status = status;
    this.emit({ type: "agents.status", data: { session, project: info?.project ?? "p1", status } });
  }

  /** A tool call without `call` gets it as the Claude runtime maps it, as from a real core. */
  message(session: SessionId, given: AgentMessage): void {
    const message = mapped(given);
    const transcript = [...(this.transcripts.get(session) ?? []), message];
    this.transcripts.set(session, transcript);
    this.emit({ type: "agents.message", data: { session, message, seq: transcript.length } });
  }

  /** What the session runs in the background now; a command's output is `output of <id>`. */
  background(session: SessionId, jobs: BackgroundJob[]): void {
    const info = this.sessions.find((s) => s.id === session);
    if (info) info.background = jobs;
    this.emit({ type: "agents.background", data: { session, jobs } });
  }

  /** The runtime says how it runs the session (`null`: without a sandbox). */
  sandboxed(session: SessionId, sandbox: SandboxReport | null): void {
    const info = this.sessions.find((s) => s.id === session);
    if (info) Object.assign(info, { sandbox, sandbox_reported: true });
    this.emit({ type: "agents.sandbox", data: { session, sandbox } });
  }

  /** A request without `call` gets it as the Claude runtime maps it. */
  ask(given: PermissionRequest): void {
    const request = { ...given, call: given.call ?? claudeCall(given.tool, given.input) };
    this.pending.push(request);
    this.emit({ type: "permissions.requested", data: request });
  }

  private answer(request: Request): unknown {
    switch (request.method) {
      case "agents.list":
        return { type: "agents.list", data: this.sessions.filter((s) => s.project === request.params.project) };
      case "agents.start": {
        const { project, prompt } = request.params;
        const info = this.addSession(project, prompt.split("\n")[0] ?? "");
        info.account = request.params.account ?? null;
        info.mode = request.params.mode;
        if (request.params.plan_first) info.planning = true;
        this.status(info.id, { state: "starting" });
        this.message(info.id, { kind: "user_text", text: prompt, from: "person" });
        return { type: "agents.session", data: { ...info } };
      }
      case "coordinator.history": {
        const log = this.coordinator.get(request.params.project);
        return {
          type: "coordinator.history",
          data: {
            entries: [...(log?.entries ?? [])],
            unread: this.unread(request.params.project),
            ...(log?.answering?.length ? { answering: [...log.answering] } : {}),
            decides: this.decides.get(request.params.project) ?? "balanced",
            ...(this.readAt.has(request.params.project) ? { read_at_ms: this.readAt.get(request.params.project) } : {}),
          },
        };
      }
      case "coordinator.stop": {
        // As the core: the lines being answered go without an answer.
        const { project } = request.params;
        const log = this.coordinator.get(project);
        if (log) log.answering = [];
        this.emit({ type: "coordinator.message", data: { project, unread: this.unread(project) } });
        return { type: "ok" };
      }
      case "coordinator.read": {
        const { project } = request.params;
        const log = this.coordinator.get(project);
        if (log) log.read = log.entries.at(-1)?.id ?? 0;
        this.emit({ type: "coordinator.message", data: { project, unread: 0 } });
        return { type: "ok" };
      }
      case "coordinator.start_over": {
        const { project } = request.params;
        const last = this.coordinator.get(project)?.entries.at(-1);
        if (last && last.kind !== "fresh") this.say(project, { kind: "fresh" });
        return { type: "ok" };
      }
      case "coordinator.undo_start_over": {
        const { project, id } = request.params;
        const log = this.coordinator.get(project);
        if (!log?.entries.some((e) => e.id === id && e.kind === "fresh")) return { type: "ok" };
        log.entries = log.entries.filter((e) => e.id !== id);
        this.emit({ type: "coordinator.message", data: { project, removed: id, unread: this.unread(project) } });
        return { type: "ok" };
      }
      case "coordinator.send": {
        // As the core's fake runtime: a question gets an answer, anything else a task.
        const { project, text } = request.params;
        // The person's finished `!` commands go with it, as the core sends them.
        for (const run of this.runs)
          if (sameAt(run, { project }) && run.to_agent === "waits" && run.state.state === "ended") {
            run.to_agent = "sent";
            this.emit({ type: "shell.changed", data: { ...run } });
          }
        const said = this.say(project, { kind: "you", text });
        const log = this.coordinator.get(project);
        if (log) log.answering = [...(log.answering ?? []), said.id];
        this.emit({
          type: "coordinator.message",
          data: { project, unread: this.unread(project), answering: [...(log?.answering ?? [])] },
        });
        if (this.answers === "hold") return { type: "ok" };
        if (text.startsWith("Remember ")) {
          this.remember(project, text.slice("Remember ".length), said.id);
          this.say(project, { kind: "reply", reply_to: said.id, text: "Noted." });
        } else if (text.trim().endsWith("?"))
          this.say(project, { kind: "reply", reply_to: said.id, text: `Answer: ${text}` });
        else if (this.decides.get(project) === "asks") this.say(project, { kind: "proposed", reply_to: said.id });
        else this.startFor(project, said.id, text);
        return { type: "ok" };
      }
      case "coordinator.later":
        return { type: "coordinator.later", data: { items: [...(this.later.get(request.params.project) ?? [])] } };
      case "coordinator.later_add": {
        const { project, title, note } = request.params;
        this.keepLater(project, title, note);
        return { type: "ok" };
      }
      case "coordinator.later_edit": {
        const { project, id, title, note } = request.params;
        const item = this.later.get(project)?.find((i) => i.id === id);
        if (!item) throw new CoreError({ code: "not_found", message: "the item not found" });
        item.title = title.trim();
        if (note?.trim()) item.note = note.trim();
        else delete item.note;
        this.emitLater(project);
        return { type: "ok" };
      }
      case "coordinator.later_drop": {
        const { project, id } = request.params;
        const items = this.later.get(project) ?? [];
        const at = items.findIndex((i) => i.id === id);
        if (at >= 0) {
          this.laterDropped.push({ project, at, item: items[at] as LaterItem });
          this.later.set(
            project,
            items.filter((_, i) => i !== at),
          );
          this.emitLater(project);
        }
        return { type: "ok" };
      }
      case "coordinator.later_undrop": {
        const { project, id } = request.params;
        const gone = this.laterDropped.find((d) => d.project === project && d.item.id === id);
        if (gone) {
          this.laterDropped = this.laterDropped.filter((d) => d !== gone);
          const items = [...(this.later.get(project) ?? [])];
          items.splice(gone.at, 0, gone.item);
          this.later.set(project, items);
          this.emitLater(project);
        }
        return { type: "ok" };
      }
      case "coordinator.later_move": {
        const { project, id, before } = request.params;
        const items = [...(this.later.get(project) ?? [])];
        const at = items.findIndex((i) => i.id === id);
        if (at < 0) return { type: "ok" };
        const [item] = items.splice(at, 1);
        const to = before === undefined ? -1 : items.findIndex((i) => i.id === before);
        items.splice(to < 0 ? items.length : to, 0, item as LaterItem);
        this.later.set(project, items);
        this.emitLater(project);
        return { type: "ok" };
      }
      case "coordinator.later_start": {
        const { project, id } = request.params;
        const items = this.later.get(project) ?? [];
        const item = items.find((i) => i.id === id);
        if (!item) throw new CoreError({ code: "not_found", message: "the item not found" });
        this.later.set(
          project,
          items.filter((i) => i !== item),
        );
        this.emitLater(project);
        const text = item.from.kind === "you" && item.note ? `${item.title}\n\n${item.note}` : item.title;
        const said = this.say(project, { kind: "you", text });
        this.startFor(project, said.id, text);
        return { type: "ok" };
      }
      case "coordinator.plan":
        return { type: "coordinator.plan", data: this.plans.get(request.params.project) ?? { on: false } };
      case "coordinator.set_plan": {
        const { project, on } = request.params;
        const plan = { ...(this.plans.get(project) ?? {}), on };
        this.plans.set(project, plan);
        this.emit({ type: "coordinator.plan", data: { project, plan } });
        return { type: "ok" };
      }
      case "coordinator.notes":
        return {
          type: "coordinator.notes",
          data: { notes: [...(this.notes.get(request.params.project) ?? [])].reverse() },
        };
      case "coordinator.note_edit": {
        const { project, id, text } = request.params;
        const note = this.notes.get(project)?.find((n) => n.id === id);
        if (!note) throw new CoreError({ code: "not_found", message: "the note is not there" });
        note.text = text;
        this.emitNotes(project);
        return { type: "ok" };
      }
      case "coordinator.forget": {
        const { project, id } = request.params;
        this.notes.set(
          project,
          (this.notes.get(project) ?? []).filter((n) => n.id !== id),
        );
        this.emitNotes(project);
        return { type: "ok" };
      }
      case "coordinator.unforget": {
        const { project, note } = request.params;
        const notes = this.notes.get(project) ?? [];
        if (!notes.some((n) => n.id === note.id))
          this.notes.set(
            project,
            [...notes, note].sort((a, b) => a.id - b.id),
          );
        this.emitNotes(project);
        return { type: "ok" };
      }
      case "coordinator.set_decides": {
        const { project, decides } = request.params;
        this.decides.set(project, decides);
        return { type: "ok" };
      }
      case "coordinator.start": {
        const { project, reply_to } = request.params;
        const asked = this.coordinator.get(project)?.entries.find((e) => e.id === reply_to);
        if (asked?.kind !== "you")
          throw new CoreError({ code: "conflict", message: "nothing waits to start for that line" });
        this.startFor(project, reply_to, asked.text);
        return { type: "ok" };
      }
      case "coordinator.apply_settings": {
        const { project, id } = request.params;
        this.say(project, { kind: "applied", settings: id });
        return { type: "ok" };
      }
      case "coordinator.not_now": {
        const { project, reply_to } = request.params;
        this.say(project, { kind: "not_started", reply_to, message: "Not started: you said not now." });
        return { type: "ok" };
      }
      case "orchestration.start": {
        const { project, prompt } = request.params;
        const said = request.params.from_coordinator ? this.say(project, { kind: "you", text: prompt }) : null;
        const info = this.addSession(project, prompt.split("\n")[0] ?? "");
        if (said)
          this.say(project, {
            kind: "started",
            reply_to: said.id,
            task: `t${this.tasks.length + 1}`,
            session: info.id,
          });
        this.status(info.id, { state: "starting" });
        if (request.params.solo) {
          info.agent = request.params.agent ?? "claude";
          if (request.params.plan_first) info.planning = true;
          info.mode = "isolated";
          const id = `t${this.tasks.length + 1}`;
          const task: Task = {
            id,
            project,
            coordinator: null,
            workers: [
              { session: info.id, name: "agent", branch: `ovra/${id}/agent`, worktree: `/wt/${id}/agent`, kept: null },
            ],
            limits: { max_workers: 1, budget_micro_usd: null },
            spent_micro_usd: 0,
            ...(request.params.attempt_of ? { attempt_of: request.params.attempt_of } : {}),
            ...(request.params.after
              ? {
                  after: request.params.after,
                  after_state: request.params.after.start === "on_top" ? "keep_first" : "waits",
                }
              : {}),
          };
          this.tasks.push(task);
          return { type: "orchestration.task", data: { ...task } };
        }
        const task: Task = {
          id: `t${this.tasks.length + 1}`,
          project,
          coordinator: info.id,
          workers: [],
          limits: { max_workers: 3, budget_micro_usd: null },
          spent_micro_usd: 0,
        };
        this.tasks.push(task);
        return { type: "orchestration.task", data: { ...task } };
      }
      case "orchestration.list":
        return { type: "orchestration.list", data: this.tasks.filter((t) => t.project === request.params.project) };
      case "board.list": {
        const entries = this.boards.get(request.params.task) ?? [];
        return {
          type: "board.entries",
          data: {
            entries: entries.slice(request.params.since ?? 0),
            next: entries.length,
            open_for_person: openForPerson(entries),
          },
        };
      }
      case "review.auto_keep":
        return { type: "review.auto_keep", data: { on: this.autoKeep } };
      case "review.set_auto_keep":
        this.autoKeep = request.params.on;
        return { type: "review.auto_keep", data: { on: this.autoKeep } };
      case "board.take_recommended":
        return { type: "board.take_recommended", data: { on: this.takeRecommended } };
      case "board.set_take_recommended":
        this.takeRecommended = request.params.on;
        return { type: "board.take_recommended", data: { on: this.takeRecommended } };
      case "policy.get":
      case "policy.set": {
        const { project } = request.params;
        if (request.method === "policy.set") this.policies.set(project, request.params.policy);
        return { type: "policy.policy", data: this.policies.get(project) ?? { rules: [] } };
      }
      case "netproxy.get_allowlist":
      case "netproxy.set_allowlist": {
        const { project } = request.params;
        if (request.method === "netproxy.set_allowlist") this.sites.set(project, request.params.allowlist.hosts);
        return {
          type: "netproxy.allowlist",
          data: { base: { hosts: [] }, project: { hosts: this.sites.get(project) ?? [] }, broad: [] },
        };
      }
      case "board.post":
      case "board.answer": {
        const entries = this.boards.get(request.params.task) ?? [];
        const { params } = request;
        const entry: BoardEntry = {
          id: `b${entries.length + 1}`,
          author: { kind: "person" },
          body:
            "question" in params
              ? { kind: "answer", question: params.question, text: params.text }
              : { kind: "note", text: params.text },
          at_ms: Date.now(),
        };
        this.boards.set(params.task, [...entries, entry]);
        return { type: "board.entry", data: entry };
      }
      case "agents.transcript": {
        const messages = (this.transcripts.get(request.params.session) ?? []).map(mapped);
        return { type: "agents.transcript", data: { messages, seq: messages.length } };
      }
      case "agents.react": {
        const { session, seq, emoji, on } = request.params;
        const next = (this.transcripts.get(session)?.length ?? 0) + 1;
        this.message(session, {
          kind: "reacted",
          back: next - seq,
          emoji,
          by: "person",
          ...(on ? {} : { off: true }),
        });
        return { type: "ok" };
      }
      case "coordinator.react": {
        const { project, id, emoji, on } = request.params;
        const entry = this.coordinator.get(project)?.entries.find((e) => e.id === id);
        if (!entry) throw new Error("no such line");
        const others = (entry.reactions ?? []).filter((r) => r.by !== "person" || r.emoji !== emoji);
        entry.reactions = on ? [...others, { emoji, by: "person" }] : others;
        this.emit({
          type: "coordinator.message",
          data: { project, entry: { ...entry }, unread: this.unread(project) },
        });
        return { type: "ok" };
      }
      case "coordinator.edit": {
        const { project, id, text } = request.params;
        const entry = this.coordinator.get(project)?.entries.find((e) => e.id === id);
        if (entry?.kind !== "you") throw new Error("only your own message can be edited");
        entry.text = text.trimEnd();
        entry.edited = true;
        this.emit({
          type: "coordinator.message",
          data: { project, entry: { ...entry }, unread: this.unread(project) },
        });
        return { type: "ok" };
      }
      case "agents.capacity":
        return { type: "agents.capacity", data: { ...this.capacity } };
      case "agents.stop":
        this.stopped.push(request.params.session);
        return { type: "ok" };
      case "agents.background_output":
        return {
          type: "agents.background_output",
          data: { output: `output of ${request.params.job}`, truncated: false },
        };
      case "agents.stop_background": {
        const { session, job } = request.params;
        const info = this.sessions.find((s) => s.id === session);
        this.background(
          session,
          (info?.background ?? []).filter((j) => j.id !== job),
        );
        return { type: "ok" };
      }
      case "agents.checkpoints":
        return { type: "agents.checkpoints", data: this.checkpoints };
      case "agents.go_back":
        return { type: "agents.went_back", data: { ...this.wentBack, can_undo: this.wentBack.restored.length > 0 } };
      case "agents.undo_go_back":
        return { type: "agents.undid_go_back", data: this.wentBack };
      case "agents.queue": {
        const info = this.sessions.find((s) => s.id === request.params.session);
        if (!info) throw new CoreError({ code: "not_found", message: "no such session" });
        this.queued += 1;
        info.queue = [...(info.queue ?? []), { id: this.queued, text: request.params.text }];
        this.emit({ type: "agents.queue", data: { session: info.id, queue: [...info.queue] } });
        return { type: "ok" };
      }
      case "agents.cancel_plan_wait": {
        const info = this.sessions.find((s) => s.id === request.params.session);
        if (info?.plan_wait_ms) {
          info.plan_wait_ms = null;
          this.emit({ type: "agents.plan_wait", data: { session: info.id } });
        }
        return { type: "ok" };
      }
      case "agents.unqueue": {
        const info = this.sessions.find((s) => s.id === request.params.session);
        const queue = info?.queue ?? [];
        if (!info || !queue.some((m) => m.id === request.params.id))
          throw new CoreError({ code: "not_found", message: "the message was already sent" });
        info.queue = queue.filter((m) => m.id !== request.params.id);
        this.emit({ type: "agents.queue", data: { session: info.id, queue: [...info.queue] } });
        return { type: "ok" };
      }
      case "agents.aside":
        return this.asideAnswer(request.params.question).then((answer) => ({ type: "agents.aside", data: { answer } }));
      case "agents.approve_plan": {
        const info = this.sessions.find((s) => s.id === request.params.session);
        if (!info?.planning) throw new CoreError({ code: "conflict", message: "not planning" });
        info.planning = false;
        this.emit({ type: "agents.planning", data: { session: info.id, planning: false } });
        return { type: "ok" };
      }
      case "agents.rename": {
        const info = this.sessions.find((s) => s.id === request.params.session);
        const title = (request.params.title.trim().split("\n")[0] ?? "").trim().slice(0, 80);
        if (!info) throw new CoreError({ code: "not_found", message: "no such task" });
        if (!title) throw new CoreError({ code: "bad_request", message: "a task needs a name" });
        info.title = title;
        info.named = true;
        this.emit({ type: "agents.renamed", data: { session: info.id, title } });
        return { type: "ok" };
      }
      case "agents.set_kind": {
        const info = this.sessions.find((s) => s.id === request.params.session);
        if (!info) throw new CoreError({ code: "not_found", message: "no such task" });
        info.kind = request.params.kind;
        info.kind_chosen = true;
        this.emit({ type: "agents.kind", data: { session: info.id, kind: info.kind } });
        return { type: "ok" };
      }
      case "browser.shot":
        return { type: "browser.shot", data: { png: "AA==" } };
      case "agents.send":
      case "browser.attach":
      case "agents.interrupt":
        return { type: "ok" };
      case "agents.resume": {
        const info = this.sessions.find((s) => s.id === request.params.session);
        if (!info) throw new CoreError({ code: "not_found", message: "no such session" });
        // Like the core, a restart forgets how the last process ran.
        Object.assign(info, { resumable: false, sandbox: null, sandbox_reported: false });
        this.status(info.id, { state: "starting" });
        this.message(info.id, { kind: "user_text", text: request.params.prompt, from: "person" });
        return { type: "agents.session", data: { ...info } };
      }
      case "agents.from_terminal":
        return { type: "agents.from_terminal", data: [...(this.fromTerminal.get(request.params.project) ?? [])] };
      case "agents.take_from_terminal": {
        const { project, id } = request.params;
        const found = this.fromTerminal.get(project)?.find((c) => c.id === id);
        if (!found) throw new CoreError({ code: "not_found", message: "this terminal conversation is gone" });
        this.fromTerminal.set(project, this.fromTerminal.get(project)?.filter((c) => c !== found) ?? []);
        const info = this.addSession(project, found.title, { state: "stopped" });
        Object.assign(info, { mode: "direct", named: true, resumable: true });
        this.message(info.id, { kind: "user_text", text: "Started in a terminal.", from: "ovra" });
        return { type: "agents.session", data: { ...info } };
      }
      case "agents.continue_in_terminal":
        return { type: "agents.in_terminal", data: { terminal: `t-${request.params.session}` } };
      case "agents.resume_interrupted": {
        const { project, session } = request.params;
        const cut = this.sessions.filter(
          (s) => s.project === project && s.interrupted && (!session || s.id === session),
        );
        for (const info of cut) {
          Object.assign(info, { interrupted: false, resumable: false });
          this.status(info.id, { state: "starting" });
        }
        return { type: "agents.resumed", data: { resumed: cut.map((s) => s.id), left: [] } };
      }
      case "agents.go_on": {
        const known = this.sessions.filter((s) => request.params.sessions.includes(s.id));
        for (const info of known) this.status(info.id, { state: "starting" });
        return { type: "agents.resumed", data: { resumed: known.map((s) => s.id), left: [] } };
      }
      case "setup.check":
        if (!this.setupReport) throw new CoreError({ code: "unavailable", message: "setup.check is not faked" });
        return { type: "setup.report", data: this.setupReport };
      case "setup.sandbox": {
        const report = this.setupReport;
        if (report?.sandbox_switch == null)
          throw new CoreError({ code: "unavailable", message: "this sandbox cannot be switched off" });
        const on = request.params.on;
        this.setupReport = {
          ...report,
          sandbox_switch: on,
          sandbox: on
            ? { state: "available", name: "Seatbelt", gaps: [], quiet: false }
            : { state: "unavailable", reason: "the macOS sandbox is turned off in Settings > Access" },
        };
        return { type: "setup.report", data: this.setupReport };
      }
      case "agents.providers":
        return { type: "agents.providers", data: this.providers.map((p) => ({ ...p })) };
      case "agents.setup":
        return { type: "agents.setup", data: { ...(this.setups[request.params.agent] ?? this.setup) } };
      case "agents.set_path":
        this.setup = { ...this.setup, path: request.params.path };
        return { type: "agents.setup", data: { ...this.setup } };
      case "agents.accounts":
        return { type: "agents.accounts", data: this.accountsOverview(request.params.project) };
      case "agents.save_account": {
        const account = { ...request.params.account };
        if (!account.id) account.id = `account-${this.accounts.length}`;
        this.accounts = [...this.accounts.filter((a) => a.account.id !== account.id), { account, setup: this.setup }];
        this.found = this.found.filter((dir) => dir !== account.config_dir);
        return { type: "agents.accounts", data: this.accountsOverview(null) };
      }
      case "agents.sign_in": {
        const { account } = request.params;
        if (this.signInFails) throw new CoreError({ code: "unavailable", message: this.signInFails });
        const ready = (setup: AgentSetup): AgentSetup => ({ ...setup, state: { state: "ready" } });
        if (account === "default") this.setup = ready(this.setup);
        this.accounts = this.accounts.map((a) => (a.account.id === account ? { ...a, setup: ready(a.setup) } : a));
        return { type: "agents.accounts", data: this.accountsOverview(null) };
      }
      case "agents.remove_account":
        this.accounts = this.accounts.filter((a) => a.account.id !== request.params.id);
        return { type: "agents.accounts", data: this.accountsOverview(null) };
      case "agents.set_default_account":
        this.defaultAccount = request.params.account === "default" ? null : request.params.account;
        return { type: "ok" };
      case "agents.set_project_account":
        if (request.params.account) this.projectAccounts.set(request.params.project, request.params.account);
        else this.projectAccounts.delete(request.params.project);
        return { type: "ok" };
      case "agents.project_config":
        return {
          type: "agents.project_config",
          data: { current: this.config, trusted: this.trustedConfig.get(request.params.project) ?? null },
        };
      case "projects.list":
        return { type: "projects.list", data: [...this.projects] };
      case "projects.groups":
        return { type: "projects.groups", data: structuredClone(this.groups) };
      case "projects.set_read_only": {
        const { id, read_only } = request.params;
        const group = this.groups.find((g) => g.projects.includes(id));
        if (!group) throw new CoreError({ code: "not_found", message: "the project is in no group" });
        group.read_only = (group.read_only ?? []).filter((p) => p !== id).concat(read_only ? [id] : []);
        return { type: "ok" };
      }
      case "projects.open": {
        const project = this.projects.find((p) => p.id === request.params.id);
        if (!project) throw new CoreError({ code: "not_found", message: "no such project" });
        return { type: "projects.project", data: project };
      }
      case "projects.trust": {
        const { id, trusted, fingerprint } = request.params;
        if (trusted && fingerprint !== this.config.fingerprint)
          throw new CoreError({ code: "conflict", message: "the project's settings changed; review them again" });
        if (trusted) this.trustedConfig.set(id, this.config);
        else this.trustedConfig.delete(id);
        return { type: "projects.project", data: { id, name: "demo", root: "/demo", last_opened_ms: null, trusted } };
      }
      case "open.url":
        return { type: "ok" };
      case "fs.create":
        if (this.files.has(request.params.path))
          throw new CoreError({ code: "conflict", message: `${request.params.path} exists` });
        this.files.set(request.params.path, "");
        return { type: "ok" };
      case "fs.write_file":
        this.files.set(request.params.path, request.params.text);
        return { type: "fs.written", data: { mtime_ms: 1 } };
      case "git.status":
        if (this.noRepo) return { type: "git.no_repo" };
        return {
          type: "git.status",
          data: {
            branch: "main",
            head: null,
            upstream: null,
            ahead: 0,
            behind: 0,
            operation: null,
            files: [],
            truncated: 0,
          },
        };
      case "fs.list_dir":
        throw new CoreError({ code: "not_found", message: "not a folder" });
      case "context.attach":
        return { type: "context.attached", data: { path: `.ovra-attachments/${request.params.name}` } };
      case "fs.read_file": {
        // Files written to `files` read back as text, pasted PNGs as small images; other files are not there.
        const path = request.params.path;
        const text = this.files.get(path);
        if (text !== undefined)
          return { type: "fs.file", data: { path, size: text.length, mtime_ms: 1, body: { kind: "text", text } } };
        if (!path.startsWith(".ovra-attachments/") || !path.endsWith(".png"))
          throw new CoreError({ code: "not_found", message: `${path} not found` });
        const body = { kind: "binary" as const, mime: "image/png", base64: "iVBO" };
        return { type: "fs.file", data: { path, size: 3, mtime_ms: 1, body } };
      }
      case "fs.list_files":
        return { type: "fs.files", data: { paths: [...this.listed], total: this.listed.length, version: 1 } };
      case "context.check":
        return {
          type: "context.checked",
          data: {
            notes: request.params.items.map((item) => {
              const key = ("path" in item ? item.path : "text" in item ? item.text : "") ?? "";
              return this.contextNotes.get(key) ?? null;
            }),
          },
        };
      case "pr.issues":
        return { type: "pr.issues", data: this.issues.map(({ number, title, url }) => ({ number, title, url })) };
      case "pr.issue": {
        const issue = this.issues.find((i) => i.number === request.params.number);
        if (!issue) throw new CoreError({ code: "not_found", message: `issue ${request.params.number}` });
        return { type: "pr.issue", data: issue };
      }
      case "pr.task":
        return { type: "pr.task", data: this.taskPrs.get(request.params.task) ?? null };
      case "pr.merge": {
        const pr = this.taskPr(request.params.task);
        if (pr.pull_request.pushed !== request.params.head)
          throw new CoreError({ code: "conflict", message: "the pull request moved" });
        pr.merged = true;
        this.prChanged();
        return { type: "ok" };
      }
      case "pr.send_comments": {
        const pr = this.taskPr(request.params.task);
        const ids = request.params.ids;
        if (!pr.held_comments.some((c) => ids.includes(c.id)))
          throw new CoreError({ code: "not_found", message: "none of these comments waits on the task" });
        pr.held_comments = pr.held_comments.filter((c) => !ids.includes(c.id));
        this.prChanged();
        return { type: "ok" };
      }
      case "pr.post_reply": {
        const pr = this.taskPr(request.params.task);
        const { comment, body } = request.params;
        const draft = pr.reply_drafts.find((d) => d.comment === comment);
        if (!draft) throw new CoreError({ code: "not_found", message: "no reply to this comment waits on the task" });
        if (draft.body !== body)
          throw new CoreError({ code: "conflict", message: "the reply changed since you read it" });
        pr.reply_drafts = pr.reply_drafts.filter((d) => d !== draft);
        this.prChanged();
        return { type: "ok" };
      }
      case "pr.branch_checks":
        return { type: "pr.branch_checks", data: this.branchPr };
      case "pr.check_log": {
        const check = this.branchPr?.failed.find((c) => c.run === request.params.run);
        if (!check || !this.branchPr) throw new CoreError({ code: "not_found", message: "no such check" });
        const text = this.logs.get(request.params.run) ?? "";
        return { type: "pr.check_log", data: { pr: this.branchPr.number, name: check.name, url: check.url, text } };
      }
      case "review.list":
        return { type: "review.list", data: this.reviews.filter((r) => r.project === request.params.project) };
      case "review.diff":
        return { type: "review.diff", data: { patch: `--- a/x\n+++ b/x\n@@ -1 +1 @@\n-old\n+new\n` } };
      case "review.approve": {
        const item = this.reviews.find((r) => r.id === request.params.id && r.state === "open");
        if (!item) throw new CoreError({ code: "conflict", message: "nothing waits to be kept" });
        Object.assign(item, { state: "approved", can_undo_keep: request.params.commit === null });
        queueMicrotask(() => this.emit({ type: "review.changed", data: { project: item.project, id: item.id } }));
        return { type: "review.done", data: { item: { ...item }, conflicts: [], restored: [] } };
      }
      case "review.undo_keep": {
        const item = this.reviews.find((r) => r.id === request.params.id && r.can_undo_keep);
        if (!item) throw new CoreError({ code: "conflict", message: "there is no keep to undo" });
        Object.assign(item, { state: "open", can_undo_keep: false });
        return { type: "review.done", data: { item: { ...item }, conflicts: [], restored: [] } };
      }
      case "review.last_step":
        return { type: "review.last_step", data: { files: this.lastSteps.get(request.params.id) ?? [] } };
      case "review.warnings":
        return { type: "review.warnings", data: { warnings: [] } };
      case "permissions.pending":
        return { type: "permissions.pending", data: [...this.pending] };
      case "permissions.answer": {
        const { id, decision } = request.params;
        if (!this.pending.some((r) => r.id === id))
          throw new CoreError({ code: "not_found", message: `${id} is not pending` });
        this.pending = this.pending.filter((r) => r.id !== id);
        this.emit({ type: "permissions.resolved", data: { id, decision } });
        return { type: "ok" };
      }
      case "orchestration.leftovers":
        return { type: "orchestration.leftovers", data: [...this.leftovers] };
      case "orchestration.remove_leftover":
        this.leftovers = this.leftovers.filter((l) => l.path !== request.params.path);
        return { type: "ok" };
      case "orchestration.retry_setup":
        return { type: "ok" };
      case "orchestration.unlink": {
        const task = this.tasks.find((t) => t.id === request.params.task);
        if (!task?.after_state) throw new CoreError({ code: "conflict", message: "nothing to unlink" });
        delete task.after_state;
        const worker = task.workers[0]?.session;
        if (request.params.drop && worker) this.status(worker, { state: "stopped" });
        return { type: "orchestration.task", data: { ...task } };
      }
      case "team.get":
        return { type: "team.setup", data: structuredClone(this.team) };
      case "team.save_template": {
        const { place, template } = request.params;
        const others = this.team.templates.filter((t) => !(t.place === place && t.template.name === template.name));
        this.team = { ...this.team, templates: [...others, { place, template: { ...template } }] };
        this.emit({ type: "team.changed", data: { project: request.params.project } });
        return { type: "ok" };
      }
      case "team.remove_template": {
        const { place, name } = request.params;
        const templates = this.team.templates.filter((t) => !(t.place === place && t.template.name === name));
        this.team = { ...this.team, templates };
        this.emit({ type: "team.changed", data: { project: request.params.project } });
        return { type: "ok" };
      }
      case "team.set_steps":
        this.team = { ...this.team, steps: { ...request.params.steps } };
        return { type: "ok" };
      case "team.set_pace":
        this.team = { ...this.team, pace: request.params.pace };
        return { type: "ok" };
      case "agents.limit":
        return { type: "agents.limit", data: { limit: this.team.agents_at_once ?? 3, default: 3, min: 1, max: 8 } };
      case "team.set_computer":
        this.team = { ...this.team, computer: request.params.computer };
        return { type: "ok" };
      case "team.set_cloud":
        this.team = { ...this.team, cloud: request.params.on };
        return { type: "ok" };
      case "team.set_more":
        this.team = { ...this.team, more: JSON.parse(JSON.stringify(request.params.more)) };
        return { type: "ok" };
      case "catalog.list":
        return { type: "catalog.items", data: { items: [...this.catalog], plugins: [] } };
      case "catalog.write_personal":
        return { type: "catalog.written", data: { mtime_ms: 1 } };
      case "shell.run": {
        const { command, ...rest } = request.params;
        const at = atOf(rest);
        if (this.runs.some((r) => sameAt(r, at) && r.state.state === "running"))
          throw new CoreError({
            code: "conflict",
            message: "a command of this task still runs",
          });
        const log = "project" in at ? this.coordinator.get(at.project) : undefined;
        const run: RunInfo = {
          id: this.runs.length + 1,
          ...at,
          command: command.trim(),
          state: { state: "running" },
          lines: [],
          dropped: 0,
          after_seq: log?.entries.at(-1)?.id ?? 0,
          started_ms: 0,
          to_agent: "waits",
        };
        this.runs.push(run);
        this.emit({ type: "shell.changed", data: { ...run } });
        return { type: "shell.run", data: { ...run } };
      }
      case "shell.list":
        return {
          type: "shell.runs",
          data: {
            runs: this.runs.filter((r) => sameAt(r, atOf(request.params))),
          },
        };
      case "shell.stop":
        this.finishRun(request.params.run, { kind: "stopped" });
        return { type: "ok" };
      case "agents.set_access": {
        const session = this.sessions.find((s) => s.id === request.params.session);
        if (session) session.access = request.params.level;
        return { type: "ok" };
      }
      case "shell.leave_out": {
        const run = this.runs.find((r) => r.id === request.params.run);
        if (run) {
          run.to_agent = "left_out";
          this.emit({ type: "shell.changed", data: { ...run } });
        }
        return { type: "ok" };
      }
      case "agents.watch_text":
        return {
          type: "agents.watch_text",
          data: request.params.sessions.flatMap((session) => {
            const written = this.written.get(session);
            return written ? [{ session, ...written }] : [];
          }),
        };
      default:
        throw new CoreError({ code: "unavailable", message: `${request.method} is not faked` });
    }
  }

  /** Starts the task for the person's line `reply_to`, as the Coordinator does. */
  private startFor(project: ProjectId, reply_to: number, text: string): void {
    const start: Request = { method: "orchestration.start", params: { project, prompt: text } };
    // Counted as a call, as the core's own start is one.
    this.calls.push(start);
    const { data } = this.answer(start) as { data: Task };
    this.say(project, { kind: "started", reply_to, task: data.id, session: data.coordinator ?? "" });
  }

  private accountsOverview(project: ProjectId | null): AccountsOverview {
    return {
      accounts: this.accounts.map((a) => ({ ...a })),
      found: [...this.found],
      project_account: project ? (this.projectAccounts.get(project) ?? null) : null,
      default_account: this.defaultAccount,
    };
  }

  addSession(project: ProjectId, title: string, status: AgentStatus = { state: "starting" }): SessionInfo {
    const info: SessionInfo = {
      id: `s${this.sessions.length + 1}`,
      project,
      agent: "claude",
      mode: "direct",
      status,
      title,
      usage: { input_tokens: 0, output_tokens: 0, cost_micro_usd: null },
      resumable: false,
      billing: null,
      sandbox: null,
      sandbox_reported: false,
      account: null,
    };
    this.sessions.push(info);
    return info;
  }
}

/**
 * The questions for the person that wait on a board, as the core lists them (`shown_to_person`,
 * orchestration/board.rs): unanswered, and settings requests asking for the very same changes as an
 * earlier one show once. A fake's copy of the core's rule; the window itself never works it out.
 */
export function openForPerson(entries: readonly BoardEntry[]): string[] {
  const answered = new Set(entries.flatMap((e) => (e.body.kind === "answer" ? [e.body.question] : [])));
  const asked = new Set<string>();
  return entries
    .filter((e) => {
      if (e.body.kind !== "question" || e.body.to.kind !== "person" || answered.has(e.id)) return false;
      const settings = e.body.settings;
      if (!settings?.length || settings.some((x) => x.key === "once")) return true;
      const key = JSON.stringify([e.body.agreement ?? false, settings]);
      if (asked.has(key)) return false;
      asked.add(key);
      return true;
    })
    .map((e) => e.id);
}
