<script lang="ts" module>
import { registerContextKeys } from "../keys/context-keys";

// This panel's own keys, for Settings > Keyboard; the panel handles them itself.
registerContextKeys(
  [
    { keys: "Enter", title: "Start the task, or send the reply" },
    { keys: "Shift+Enter", title: "New line" },
  ].map((key) => ({ ...key, where: "Agents" })),
);
</script>

<script lang="ts">
// Agent sessions of the open project: a compact list of tasks with a start
// box under it; a row opens its transcript, where the person replies, stops
// and closes it. Enter sends from a text field (Ctrl+Enter or Cmd+Enter
// too); Shift+Enter starts a new line.
import KeepAwakeButton from "../power/KeepAwakeButton.svelte";
import { tick, untrack } from "svelte";
import { describeTool } from "../approvals/describe";
import { approvalQueue } from "../approvals/queue.svelte";
import Board from "../board/Board.svelte";
import { type WorkerChanges, whoChanges } from "../board/describe";
import { taskBoards } from "../board/boards.svelte";
import { Away } from "../focus/away.svelte";
import { focusMode, peekFrom } from "../focus/mode.svelte";
import { focusSections } from "../focus/model";
import { sessionBrowsers } from "../browser/browser.svelte";
import { browserPicks, pickLabel } from "../browser/picks.svelte";
import { listCommands, registerCommand } from "../keys/commands";
import type {
  AccountState,
  AgentKind,
  AgentModel,
  ContextItem,
  FileChange,
  ProjectId,
  SessionId,
  SessionInfo,
} from "../lib/protocol";
import { MAX_QUEUED, type QueuedMessage } from "../lib/protocol/agents";
import { CoreError } from "../lib/transport";
import { isMenuKey, type MenuEntry, openContextMenu } from "../menu/context-menu.svelte";
import { projectSandbox } from "../settings/sandbox";
import { useOvra } from "../shell/context";
import LinkedRepos from "./LinkedRepos.svelte";
import { reveal } from "./reveal.svelte";
import { approvalPlace, ROOMY_PX } from "../approvals/place.svelte";
import { reviewInbox } from "../inbox/reviews.svelte";
import { decidesInTask } from "../inbox/task-decision";
import TryIt from "../browser/TryIt.svelte";
import AfterKeep from "../inbox/AfterKeep.svelte";
import AfterUndo from "../inbox/AfterUndo.svelte";
import PrDialog from "../inbox/PrDialog.svelte";
import StepScope from "../inbox/StepScope.svelte";
import TaskDecision from "../inbox/TaskDecision.svelte";
import Icon from "../shell/Icon.svelte";
import { menuTarget } from "../shell/menu";
import type { Workspace } from "../shell/workspace.svelte";
import ContextInput from "./ContextInput.svelte";
import { agentAsks, contextDrafts, type Suggestion } from "./context.svelte";
import { resultText, undoneTurns } from "./checkpoints";
import { signedOutError } from "./errors";
import Attention from "./Attention.svelte";
import FirstSteps from "./FirstSteps.svelte";
import { hints } from "./hints.svelte";
import { latestPassport } from "./passport";
import Passport from "./Passport.svelte";
import { agentPrefs } from "./prefs.svelte";
import Leftovers from "./Leftovers.svelte";
import SlashMenu from "./SlashMenu.svelte";
import { chatLink } from "./links";
import { diskLabel, pressureNote, resourcesLine, resourcesTip } from "./resources";
import { listWarning, sandboxGaps, sandboxLine, sandboxState } from "./sandbox";
import { autoArchive } from "./archive.svelte";
import { agentSessions, openReviews, usageText } from "./sessions.svelte";
import AccountPicker from "./setup/AccountPicker.svelte";
import { billedShort, paidText, signInCommand } from "./setup/claude-texts";
import { setupAsks } from "./setup/asks.svelte";
import AgentSetup from "./setup/AgentSetup.svelte";
import { claudeAccounts, DEFAULT_ACCOUNT } from "./setup/claude-accounts.svelte";
import ProjectTrust from "./setup/ProjectTrust.svelte";
import { isBusy, isEnded } from "./status";
import { providers } from "./providers.svelte";
import { inFolder } from "./steps";
import { interruptedLine } from "./stuck";
import AgentScreen from "./AgentScreen.svelte";
import Transcript from "./Transcript.svelte";
import PlanBar from "./PlanBar.svelte";
import QueuedMessages from "./QueuedMessages.svelte";
import SideAnswers from "./SideAnswers.svelte";
import { asides as sideQuestions } from "./asides.svelte";
import { asideQuestion } from "./slash";
import WorkerSetup from "./WorkerSetup.svelte";
import { secretLooking } from "./worktrees";
import { REPORT_DIR, reportFile, reportOf, reportPath, taskPrompt } from "./report";
import { itemPrompt, listItems } from "./items";
import ItemTasks from "./ItemTasks.svelte";
import { TaskRows } from "./rows";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { sessionSummary } from "./summary";
import TaskSummary from "./TaskSummary.svelte";
import {
  attemptAgents,
  MODE_WORDS,
  modesFor,
  rememberAgent,
  rememberedAgent,
  rememberedMode,
  rememberedModel,
  rememberMode,
  rememberModel,
  type TaskMode,
} from "./task-mode";

const { transport, workspace } = useOvra();
const sessions = agentSessions(transport);
const picks = browserPicks(transport);
const accounts = claudeAccounts(transport);
const names = providers(transport);
const asides = sideQuestions(transport);
const approvals = approvalQueue(transport);
const drafts = contextDrafts(transport);
const browsers = sessionBrowsers(transport);
const boards = taskBoards(transport);
const rows = new TaskRows(sessions, boards);

/** `more`: what choosing it means, in the menu; the hint under the box adds the sandbox. */
const MODES: { id: TaskMode; label: string; more: string }[] = (["here", "own", "split", "research"] as const).map(
  (id) => ({ id, ...MODE_WORDS[id] }),
);

/** The session whose transcript is open; null shows the list. */
let selected = $state<SessionId | null>(null);
let prompt = $state("");
let reply = $state("");
let busy = $state(false);
let error = $state<string | null>(null);
/** Why the last start failed; `setup` points to the agent's setup card. */
let startError = $state<{ text: string; setup: boolean } | null>(null);
/** Started from the form and not yet past starting: its failure is a start error. */
let launched = $state<SessionId | null>(null);
/** What `launched` was asked to do. */
let launchedPrompt = "";
/** How the next task runs; the last choice is kept per project. */
let mode = $state<TaskMode>("here");
/** Which agent the person picked for the next task; the last choice is kept per project. */
let picked = $state<AgentKind>("claude");
/** The agent that runs the next task: the picked one while it can start, Claude otherwise (the pick comes back once it can). */
const agent = $derived(names.startable.includes(picked) ? picked : "claude");
/** The Claude model picked for the next task, kept per project; null for the account's default. */
let pickedModel = $state<AgentModel | null>(null);
/** What the next task asks for: only Claude, and only once Settings offers the picker. */
const model = $derived(agent === "claude" && agentPrefs.pickModel ? pickedModel : null);
/** The modes the chosen agent can run in. */
const offered = $derived(modesFor(agent, names.info(agent)?.capabilities));
/** The chosen mode, or the agent's first when it cannot run in that one. */
const how = $derived(offered.includes(mode) ? mode : (offered[0] ?? "own"));
/** How many agents try the next task, each in its own copy (Settings > Agents offers it). */
let tries = $state(1);
/** Other projects the task changes too (`docs/specs/multi-repo.md`): Claude in its own copy only. */
let linkedRepos = $state<ProjectId[]>([]);
const linking = $derived(how === "own" && agentPrefs.multiRepo && agent === "claude");
const repos = $derived(linking ? linkedRepos : []);
/** Who makes each attempt; one agent unless the person turned attempts on and chose more, without other repositories. */
const attempting = $derived(
  how === "own" && agentPrefs.attempts && repos.length === 0 ? attemptAgents(agent, names.startable, tries) : [agent],
);
/** The next task plans first, where Settings > Agents offers it. */
let planFirst = $state(true);
/** Plan first is offered: the person turned it on, and Ovra can hold the agent's file changes. */
const offersPlan = $derived(
  agentPrefs.planFirst &&
    (how === "here" || how === "own") &&
    attempting.every((a) => names.info(a)?.capabilities.enforced_policy === true),
);
let promptField = $state<HTMLTextAreaElement>();
/** The agent's setup card is open although the agent is ready (from the start form's footer button). */
let setupOpen = $state(false);
let replyField = $state<HTMLTextAreaElement>();
/** The @ menus and chips of the start box and the reply box. */
let taskContext = $state<ContextInput>();
let replyContext = $state<ContextInput>();
let taskSlash = $state<SlashMenu>();
let replySlash = $state<SlashMenu>();
/** The account the picker shows; null while there is only one. */
let account = $state<string | null>(null);
/** Transcripts asked for to tell a failed turn from a done one. */
const asked = new Set<SessionId>();

const project = $derived(workspace.project);
/** The new-task box's chips are the project's own. */
const newBox = $derived(`new:${workspace.project?.id ?? ""}`);
const list = $derived(project ? sessions.shown(project.id) : []);
/** How many of the project's agents work, of how many may. */
const capacity = $derived(project ? sessions.capacity.get(project.id) : undefined);
/** Why queued workers wait although a place may be free. */
const pressure = $derived(project ? sessions.pressure.get(project.id) : undefined);
/** The disk the project's worktrees use, once counted. */
const projectDisk = $derived(project ? sessions.disk.get(project.id) : undefined);
/** "No sandbox" for the whole list, once under the header. */
const unsandboxed = $derived(listWarning(list));
const current = $derived(list.find((s) => s.id === selected) ?? null);
/** Whether any of the project's tasks is archived: History opens them. */
const archived = $derived(project ? sessions.inProject(project.id).some((s) => sessions.closed.has(s.id)) : false);
/** Kept and discarded tasks go to the archive once the person leaves them; History opens it. */
const archive = autoArchive(sessions);
$effect(() => {
  if (project) archive.sweep(project.id, current?.id ?? null);
});
const messages = $derived(current ? sessions.transcripts.get(current.id) : undefined);
/** What the open session's process ran with, when the person asked to see it. */
const passport = $derived(agentPrefs.showPassport && messages ? latestPassport(messages) : null);
/** The open task's board, if the open session is a task's coordinator. */
const currentTask = $derived.by(() => {
  const role = current ? sessions.roles.get(current.id) : undefined;
  return role?.kind === "coordinator" ? role.task : null;
});
/** What each worker of the open task changed, for the board's "Who changes what". */
const taskChanges = $derived.by((): WorkerChanges[] => {
  if (!current || !currentTask) return [];
  return sessions.workers(current.id).map((id) => ({
    worker: workerName(id) ?? id,
    paths: sessions.changes(id).flatMap((f) => (f.from ? [f.path, f.from] : [f.path])),
    // As the core: an ended worker's claims, or a discarded one's, no longer count.
    active: !isEnded(sessions.byId.get(id)?.status ?? { state: "idle" }) && sessions.reviews.get(id)?.state !== "rejected",
  }));
});
/** Files two workers of the open task claim or change: the Board tab says so. */
const taskOverlaps = $derived(
  currentTask ? whoChanges(boards.entries.get(currentTask) ?? [], taskChanges).filter((r) => r.overlap).length : 0,
);
/** A task shows its conversation or its board; a task opens on its conversation. */
let tab = $state<"talk" | "board">("talk");
/** The open session's id: unlike `current`, it changes only when another session opens. */
const currentId = $derived(current?.id ?? null);
$effect.pre(() => {
  void currentId;
  tab = "talk";
});

/** Left and Right move between a task's tabs, as in any tab list. */
function tabKeys(event: KeyboardEvent): void {
  if (event.code !== "ArrowLeft" && event.code !== "ArrowRight") return;
  event.preventDefault();
  tab = tab === "talk" ? "board" : "talk";
  void tick().then(() => document.getElementById(`task-tab-${tab}`)?.focus());
}
// Every listed task's board is watched, so a question for the person shows on its row.
$effect(() => {
  for (const s of list) {
    const role = sessions.roles.get(s.id);
    if (role?.kind === "coordinator") boards.watch(role.task);
  }
});
/** Elements picked in the session's browser, sent with the next reply. */
const chips = $derived(current ? picks.of(current.id) : []);
/** The open session's browser pages, offered as screenshots in the reply's @ menu. */
const pageSuggestions = $derived(
  current
    ? browsers.of(current.id).map(
        (page): Suggestion => ({ what: { kind: "page", page: page.id }, label: "Screenshot", detail: page.title || page.url }),
      )
    : [],
);
const sandbox = $derived(current ? sandboxLine(sandboxState(current), isEnded(current.status)) : null);
const gaps = $derived(current ? sandboxGaps(sandboxState(current), isEnded(current.status)) : null);
/**
 * The open task's own request is on its card in the task, with "No sandbox"
 * beside its title: the header's line gives way while it is, so it is said once.
 */
const cardWarns = $derived(
  current !== null && approvalPlace.slot !== null && approvalPlace.roomy && approvals.pending.some((r) => r.session === current.id),
);
/** How the project's newest session that said so runs: the next one most likely runs the same way. */
const sandboxWord = $derived.by(() => {
  const known = projectSandbox(list);
  return known ? { sandboxed: ", in a sandbox", none: ", without a sandbox" }[known] : "";
});
/** The line under the header says "No sandbox" already: the hint does not say it again. */
const modeSandbox = $derived(unsandboxed ? "" : sandboxWord);
const modeHint = $derived(
  how === "here"
    ? `Changes your files${modeSandbox}; asks first.`
    : how === "research"
      ? `Reads only${modeSandbox}; changes nothing.`
      : how === "own"
        ? repos.length > 0
          ? `Copies of this and ${repos.length === 1 ? "1 other repository" : `${repos.length} other repositories`}${modeSandbox}; you review each.`
          : attempting.length > 1
          ? `${attempting.length} attempts (${attempting.map((a) => names.name(a)).join(", ")}), each on a copy${modeSandbox}; keep the best.`
          : offered.includes("here")
          ? `Works on a copy${modeSandbox}; you review.`
          : `${names.name(agent)} works only on a copy: Ovra cannot enforce its rules in this folder.`
        : `Up to 3 copies${modeSandbox}; you review.`,
);
/** The mode menu is open. */
let modeMenu = $state(false);
/** Mod+Enter came with nothing typed: the field says what it needs. */
let typeFirst = $state(false);
/** The task row the list's one Tab stop is on; null: the first. */
let rowFocus = $state<SessionId | null>(null);
/** Focus is in the start box. */
let startFocus = $state(false);
/**
 * Tasks run and requests wait: the start box folds to its field, until
 * focused or holding text, so the list and the requests keep the room.
 */
const foldStart = $derived(
  list.length > 0 &&
    approvals.pending.length > 0 &&
    !startFocus &&
    !modeMenu &&
    !prompt.trim() &&
    !startError &&
    drafts.of(newBox).length === 0,
);
let modeList = $state<HTMLElement>();
/** Projects known not to be git repositories: Split into parts cannot run there. */
let noRepo = $state<string | null>(null);
const noGit = $derived((how === "split" || how === "own") && project !== null && noRepo === project.id);
/** The open session cannot go on: its account is signed out. */
const signedOut = $derived(current ? signedOutError(current.status, messages) : null);
/** A signed-in account to start over with, other than the one that failed. */
const fallback = $derived.by((): AccountState | undefined => {
  // A Split-into-parts worker is not started again on its own: that would make
  // it a new solo task outside its coordinator's. Its task is retried from the coordinator.
  const role = current ? sessions.roles.get(current.id) : undefined;
  if (role?.kind === "worker" && role.coordinator !== null) return undefined;
  const ready = accounts.signedIn;
  return ready && ready.account.id !== (current?.account ?? DEFAULT_ACCOUNT) ? ready : undefined;
});
/**
 * No Claude account can run a task yet (not installed, signed out, too old):
 * the field is off and says the one thing to do; the setup card above shows how.
 */
const setupFirst = $derived.by((): string | null => {
  if (agent !== "claude" || accounts.overview === null || accounts.signedIn) return null;
  const state = accounts.state(account ?? accounts.projectAccount)?.setup.state.state;
  const name = names.name();
  if (state === "not_found") return `Install ${name} to give it tasks: the steps are above.`;
  if (state === "signed_out") return `Sign in to ${name} to give it tasks: see above.`;
  return `Set up ${name} to give it tasks: see above.`;
});
/** The account a new task would start with is known to be signed out. */
const blocked = $derived(agent === "claude" && accounts.signedOut(account ?? accounts.projectAccount));
/** Every place is taken: In this folder waits in line (Split into parts queues its workers). */
const atCap = $derived((how === "here" || how === "own") && capacity !== undefined && capacity.working >= capacity.limit);
/** Research has places of its own (ADR 0013); all taken, or none in Settings. */
const researchFull = $derived(
  how === "research" && capacity !== undefined && capacity.research_working >= capacity.research_limit,
);
/** Why Start cannot work right now, said before the press instead of after it. */
/**
 * The task that works in the project's own folder: one at a time there, so
 * "In this folder" says so before Start, with the way on (NEW-1, ORCH-4).
 */
const holder = $derived(
  list.find((s) => s.mode === "direct" && sessions.roles.get(s.id)?.kind !== "coordinator" && !isEnded(s.status)) ??
    null,
);
const heldHere = $derived(mode === "here" && holder !== null);

const startBlock = $derived(
  blocked
    ? "The account is signed out"
    : noGit
      ? `${MODES.find((m) => m.id === how)?.label} needs git`
      : researchFull
        ? capacity?.research_limit === 0
          ? "Research is off in Settings"
          : `All ${capacity?.research_limit} research agents are busy`
        : heldHere
          ? "Another task has this folder"
          : null,
);
const usable = $derived(accounts.signedIn);
/** Who pays for the next task, in two or three words; it opens the agent's setup. */
const billing = $derived.by(() => {
  if (agent !== "claude") return "its own sign-in";
  const state = accounts.state(account ?? accounts.preferred);
  // Not installed or signed out: the setup card says what to do; the footer must not say Ready.
  const setup = state?.setup.state.state;
  if (setup === "not_found") return "Not installed";
  if (setup === "signed_out") return "Signed out";
  if (setup && setup !== "ready") return "Needs setup";
  const paid = state?.setup.billing;
  if (!paid) return "Ready";
  const many = accounts.list.length > 1 && state ? `${state.account.name} · ` : "";
  return `${many}${billedShort(paid)}`;
});
/** An API key bills the next task: the footer says it in the warning colour. */
const billingKey = $derived(accounts.state(account ?? accounts.preferred)?.setup.billing?.kind === "api_key");

/** Whether the project is a git repository. */
function checkGit(id: string): void {
  transport
    .call({ method: "git.status", params: { project: id } })
    .then((reply) => {
      noRepo = reply.type === "git.no_repo" ? id : noRepo === id ? null : noRepo;
    })
    .catch(() => {});
}

$effect(() => {
  if (prompt.trim()) typeFirst = false;
});

// Asked once a mode that works on copies is chosen, or an answer lists items to hand out.
$effect(() => {
  const id = project?.id;
  if (!id || (how !== "split" && how !== "own" && !hasItems)) return;
  untrack(() => checkGit(id));
});

/** Runs the shell's command `id` (History is the shell's view). */
function runCommand(id: string): void {
  void listCommands()
    .find((c) => c.id === id)
    ?.run();
}

/** The Git area's "Set up git" (`git init`), then the question again. */
async function setUpGit(id: string): Promise<void> {
  await listCommands()
    .find((c) => c.id === "git.init")
    ?.run();
  checkGit(id);
}

/** Where the menu opens: fixed, above its button, so the start box's own scrolling never clips it. */
let menuAt = $state({ left: 0, bottom: 0 });

async function toggleModes(open: boolean): Promise<void> {
  const box = document.querySelector("[data-testid=agent-mode]")?.getBoundingClientRect();
  if (box) menuAt = { left: box.left, bottom: window.innerHeight - box.top + 4 };
  modeMenu = open;
  if (!open) return;
  await tick();
  modeList?.querySelector<HTMLElement>("[aria-checked=true]")?.focus();
}

function pickMode(id: TaskMode): void {
  mode = id;
  modeMenu = false;
  if (project) rememberMode(project.id, id);
  document.querySelector<HTMLElement>("[data-testid=agent-mode]")?.focus();
}

function onModeKey(event: KeyboardEvent): void {
  const items = [...(modeList?.querySelectorAll<HTMLElement>("[role=menuitemradio]") ?? [])];
  if (event.code === "Escape" || event.code === "Tab") {
    if (event.code === "Escape") event.preventDefault();
    modeMenu = false;
    document.querySelector<HTMLElement>("[data-testid=agent-mode]")?.focus();
    return;
  }
  const next = menuTarget(event, items);
  if (next) {
    event.preventDefault();
    next.focus();
  }
}
/** A direct session's own files once its turn is over; a worker's live in its worktree, so Reviews shows them. */
const changed = $derived(
  current && current.mode === "direct" && sessions.roles.get(current.id)?.kind !== "worker" && !isBusy(current.status)
    ? sessions.changes(current.id)
    : [],
);
/** An idle research session's answer, for Save as doc and Turn into task. */
const report = $derived(
  current && current.mode === "research" && !isBusy(current.status) ? reportOf(messages) : null,
);
/** An ended task's outcome in three lines, when its agent wrote them; research answers with a report instead. */
const outcome = $derived(
  current && current.mode !== "research" && !isBusy(current.status)
    ? sessionSummary(sessions.reviews.get(current.id), messages)
    : null,
);
/** Where the open session's report was saved, while that report is the one shown. */
let savedReport = $state<{ session: SessionId; report: string; path: string } | null>(null);
const saved = $derived(
  savedReport && current && savedReport.session === current.id && savedReport.report === report
    ? savedReport.path
    : null,
);
/** The question the report answers: the person's first message. */
const question = $derived.by(() => {
  const first = messages?.find((m) => m.kind === "user_text" && m.from === "person");
  return first?.kind === "user_text" ? first.text : (current?.title ?? "Research");
});

/** Save as doc: a new file under docs/research/, written by the person's press, then opened. */
function saveReport(): Promise<void> {
  const id = current?.id;
  const text = report;
  const at = project?.id;
  if (!id || !text || !at) return Promise.resolve();
  return run(async () => {
    const now = new Date();
    for (let n = 1; n <= 20; n++) {
      const path = reportPath(question, now, n);
      try {
        await transport.call({ method: "fs.create", params: { project: at, path } });
      } catch (err) {
        if (err instanceof CoreError && err.error.code === "conflict") continue;
        throw err;
      }
      await transport.call({
        method: "fs.write_file",
        params: { project: at, path, text: reportFile(question, text), expected_mtime_ms: null },
      });
      savedReport = { session: id, report: text, path };
      openFile(path, "edit");
      return;
    }
    throw new Error(`every name for this report in ${REPORT_DIR} is taken`);
  });
}

/** Turn into task: the form switches to Split into parts with the findings quoted; the person says what to do and starts it. */
async function toTask(): Promise<void> {
  if (!report) return;
  prompt = taskPrompt(question, report);
  mode = "split";
  if (project) rememberMode(project.id, "split");
  selected = null;
  await tick();
  promptField?.focus();
  promptField?.setSelectionRange(prompt.length, prompt.length);
}

/** The numbered items of an idle session's last answer, which the person can hand to agents of their own. */
const lastAnswer = $derived(current && !isBusy(current.status) ? reportOf(messages) : null);
const items = $derived(lastAnswer ? listItems(lastAnswer) : []);
const hasItems = $derived(items.length > 0);
/** The items already started from the open session's answer, while it is the one shown. */
let startedItems = $state<{ session: SessionId; answer: string; ns: number[] } | null>(null);
const itemsStarted = $derived(
  startedItems && current && startedItems.session === current.id && startedItems.answer === lastAnswer
    ? startedItems.ns
    : null,
);
/** Places free under the agent limit; agents already in line take theirs first. */
const freePlaces = $derived(capacity ? Math.max(0, capacity.limit - capacity.working - capacity.queued) : undefined);
const itemsBlock = $derived(
  agent === "claude" && accounts.signedOut(account ?? accounts.projectAccount)
    ? "The account is signed out."
    : project && noRepo === project.id
      ? "Needs git: each item works on a separate copy of the project."
      : null,
);

/**
 * Do 1, 3 and 5: each picked item starts its own agent in its own copy, with
 * the agent and account the task form has picked. Beyond the agent limit
 * the core queues them; the open session stays open.
 */
function startItems(ns: number[]): Promise<void> {
  const id = current?.id;
  const at = project?.id;
  const from = lastAnswer;
  const asked = question;
  const picked = items.filter((item) => ns.includes(item.n));
  if (!id || !at || !from || picked.length === 0) return Promise.resolve();
  return run(async () => {
    const use = agent === "claude" ? account : null;
    if (use && use !== accounts.projectAccount) await accounts.setProject(at, use);
    const done: number[] = [];
    try {
      for (const item of picked) {
        await sessions.startSolo(at, itemPrompt(asked, item, picked.length - 1), agent, [], model);
        done.push(item.n);
      }
    } finally {
      if (done.length > 0) startedItems = { session: id, answer: from, ns: done };
    }
  });
}

/** A task's workers, or a worker itself, whose changes wait in Reviews. */
const waiting = $derived.by(() => {
  const kind = current ? sessions.roles.get(current.id)?.kind : undefined;
  if (!current || !kind) return 0;
  if (kind === "coordinator") return sessions.waitingInTask(current.id);
  return sessions.waitsForReview(current.id) ? 1 : 0;
});
const inbox = reviewInbox(transport);
/**
 * The open task's one review, when it is plain enough to decide in the task
 * (inbox/task-decision.ts): Keep changes, Discard… and Ask for changes sit
 * in the task then, under its summary. Others say "Review".
 */
/** The open task's one review waiting for the person, if it has exactly one. */
const waitingHere = $derived.by(() => {
  if (!current || isBusy(current.status) || current.mode === "research") return null;
  const own = new Set([current.id, ...sessions.workers(current.id)]);
  const items = inbox.waiting.filter((i) => own.has(i.session));
  return items.length === 1 ? (items[0] ?? null) : null;
});
const decision = $derived(waitingHere && decidesInTask(waitingHere, inbox.items) ? waitingHere : null);
/**
 * The open task's one review once it was kept and nothing of the task waits
 * or works: the task says "Kept." and offers what comes next (AfterKeep).
 */
const kept = $derived.by(() => {
  if (!current || decision || isBusy(current.status) || current.mode === "research") return null;
  const own = new Set([current.id, ...sessions.workers(current.id)]);
  const items = inbox.items.filter((i) => own.has(i.session));
  const [only] = items;
  return items.length === 1 && only?.state === "approved" && !only.can_undo_take ? only : null;
});
/**
 * The open task's one review once "Undo these changes" put the folder back
 * (In this folder only): the task says "Undone." and can put the changes back.
 */
const undoneReview = $derived.by(() => {
  if (!current || decision || kept || isBusy(current.status) || current.mode !== "direct") return null;
  const items = inbox.items.filter((i) => i.session === current.id);
  const [only] = items;
  return items.length === 1 && only?.mode === "direct" && only.state === "rejected" ? only : null;
});
/** The kept review whose "Open pull request…" dialog is open. */
let keptPr = $state<string | null>(null);
/**
 * The open task's files, for Tasks' Changes column (docs/specs/tasks-window.md):
 * those waiting in Reviews for it or its workers, else what it changed here.
 * Each opens in Code: a review in Reviews, a file here as its diff.
 */
const taskFiles = $derived.by((): { key: string; path: string; meta: string; open: () => void }[] => {
  if (!current) return [];
  const id = current.id;
  const own = new Set([id, ...sessions.workers(id)]);
  const waiting = inbox.waiting.filter((i) => own.has(i.session));
  if (waiting.length > 0)
    return waiting.flatMap((item) =>
      // Two workers may change the same file: each review's own entry.
      (inbox.filesOf(item) ?? []).map((f) => ({
        key: `${item.id}:${f.path}`,
        path: f.path,
        meta: `+${f.additions} −${f.deletions}`,
        open: () => reviewOf(id),
      })),
    );
  return sessions.changes(id).map((f) => ({
    key: f.path,
    path: f.path,
    meta: f.kind === "modified" ? `+${f.additions} −${f.deletions}` : changeText(f),
    open: () => showChange(f),
  }));
});

/** The session whose first "Done · Changed …" line shows; said once, then never again. */
let doneLine = $state<SessionId | null>(null);
$effect(() => {
  const id = current?.id;
  if (!id || changed.length === 0 || hints.has("done_line")) return;
  untrack(() => {
    doneLine = id;
    hints.mark("done_line");
  });
});
/** A task waits for review, and nobody opened a review yet: one line says what Review does. */
const reviewHint = $derived(!hints.has("reviewed") && list.some((s) => chip(s)?.tone === "ok"));

/** The first steps' "Check the work": the first task that asks the person, else the first whose changes wait. */
const asking = $derived(list.find((s) => chip(s)?.tone === "warn") ?? null);
const reviewable = $derived(asking ? null : (list.find((s) => chip(s)?.tone === "ok") ?? null));
/** With nothing working, asking or to review: the task that ended, for Get started's last step. */
const ended = $derived.by(() => {
  if (asking || reviewable || list.some((s) => isBusy(s.status) || s.status.state === "queued")) return undefined;
  const last = list.find((s) => ["idle", "stopped", "failed"].includes(s.status.state));
  return last ? { failed: last.status.state === "failed", open: () => open(last.id) } : undefined;
});

/** Opens a task that asks something and moves to its request, so Y or N answers it. */
async function answer(id: SessionId): Promise<void> {
  open(id);
  await tick();
  await listCommands()
    .find((c) => c.id === "approvals.focus")
    ?.run();
}

/** Back to the task list, on the row of the task that was open (round 11, A11Y-6). */
async function backToList(id: SessionId): Promise<void> {
  open(null);
  await tick();
  // Only when focus fell with the task view, not if it went somewhere since.
  if (document.activeElement && document.activeElement !== document.body) return;
  document.querySelector<HTMLElement>(`.session-list .row-button[data-session="${CSS.escape(id)}"]`)?.focus();
}

/** Back to the task list, where the trust card opens its lists. */
async function reviewTrust(): Promise<void> {
  open(null);
  await tick();
  await listCommands()
    .find((c) => c.id === "projects.review_trust")
    ?.run();
}

/** Opens Reviews on a task's changes: a task's all its workers', a session's its own. */
function reviewOf(id: SessionId): void {
  openReviews(sessions.roles.get(id)?.kind === "coordinator" ? sessions.workers(id) : [id]);
}

/** The task the person pressed Close on: it asks once before closing it with its workers. */
let confirming = $state<SessionId | null>(null);
/** Planning coordinators take no place, so the count says them apart. */
const planning = $derived(project ? sessions.planning(project.id) : 0);
/** The header's count: "2 of 3", then what else runs or waits. */
const capacityParts = $derived(
  capacity
    ? [
        `${capacity.working} of ${capacity.limit}`,
        capacity.queued > 0 ? `${capacity.queued} queued` : "",
        planning ? `${planning} planning` : "",
        capacity.research_working > 0 ? `${capacity.research_working} researching` : "",
        pressure ? pressureNote(pressure) : "",
      ].filter(Boolean)
    : [],
);

$effect(() => {
  const id = project?.id;
  if (!id) return;
  untrack(() => {
    selected = null;
    mode = rememberedMode(id);
    picked = rememberedAgent(id);
    pickedModel = rememberedModel(id);
    error = null;
    startError = null;
    launched = null;
    sessions.show(id).catch((err: unknown) => (error = `Could not list sessions: ${text(err)}`));
  });
});

// "While you were away" (docs/specs/focus-mode.md), at the top of the list in Tasks:
// after a break, what ended meanwhile and what waits now.
const away = new Away();
const ends = $derived(project && focusMode.on ? focusSections(sessions, project.id) : null);
const moment = () => ({
  done: ends?.done ?? [],
  waiting: approvals.pending.length + (ends?.reviews.length ?? 0),
});
const here = () => focusMode.on && away.here(Date.now(), moment());
const left = () => focusMode.on && away.left(Date.now(), moment());

/** In Tasks, which spans the window, a window from TWO_PANE_PX wide shows the list beside the open task. */
let windowWidth = $state(0);
const TWO_PANE_PX = 720;
const twoPane = $derived(focusMode.on && windowWidth >= TWO_PANE_PX);
/** Tasks from THREE_PANE_PX shows the open task's changes in a column of their own. */
const THREE_PANE_PX = 1100;
/** A review of the open task had an earlier turn: Changes can show only the last step. */
const stepScoped = $derived.by(() => {
  if (!current) return false;
  const own = new Set([current.id, ...sessions.workers(current.id)]);
  return inbox.waiting.some((i) => own.has(i.session) && i.last_step);
});
const threePane = $derived(twoPane && windowWidth >= THREE_PANE_PX && (taskFiles.length > 0 || stepScoped));

/** How tall the window is: a short one (zoomed, small) leaves the cards at the column's top, where they come first. */
let windowHeight = $state(0);
// The approval cards of the open task show in its conversation (approvals/place.svelte.ts).
$effect(() => {
  approvalPlace.task = current?.id ?? null;
});
$effect(() => {
  approvalPlace.roomy = windowHeight === 0 || windowHeight >= ROOMY_PX;
});
$effect(() => {
  approvalPlace.open = (id) => {
    if (id) reveal.session = id;
    else open(null);
  };
  return () => {
    approvalPlace.open = null;
    approvalPlace.task = null;
  };
});

// History asked for a session: it opens once it is among this project's (after the reset above).
$effect(() => {
  const id = reveal.session;
  if (!id || !project || sessions.byId.get(id)?.project !== project.id) return;
  untrack(() => {
    reveal.session = null;
    sessions.reopen(id);
    open(id);
  });
});

// A session that fails before it gets going (claude missing, say) failed to
// start: back to the start box, with the prompt to try again.
$effect(() => {
  const failed = list.find((s) => s.id === launched);
  if (!failed || failed.status.state === "starting") return;
  if (failed.status.state === "failed") {
    startError = { text: `${names.name(failed.agent)} could not start: ${failed.status.message}`, setup: true };
    untrack(() => {
      if (selected === failed.id) selected = null;
      if (!prompt) prompt = launchedPrompt;
    });
  }
  launched = null;
});

// Sessions that existed before this window (or a resync): fetch the open
// one's transcript.
$effect(() => {
  const id = current?.id;
  if (id && !messages) untrack(() => sessions.loadTranscript(id).catch(() => {}));
});

// And once those of sessions whose last turn may have failed, so their row says so.
$effect(() => {
  const wanted = list.filter((s) => s.status.state === "idle" || s.status.state === "stopped");
  untrack(() => {
    for (const s of wanted)
      if (!sessions.transcripts.has(s.id) && !asked.has(s.id)) {
        asked.add(s.id);
        sessions.loadTranscript(s.id).catch(() => asked.delete(s.id));
      }
  });
});

$effect(() => {
  const off = [
    registerCommand({ id: "agents.new_session", title: "New task", keys: "Mod+N", run: newTask }),
    registerCommand({
      id: "agents.add_account",
      title: "Use another account…",
      category: "Agents",
      keywords: ["account", "sign in", "work", "personal"],
      run: () => askSetup("account"),
    }),
    registerCommand({
      id: "agents.set_claude_path",
      title: "Set path to claude…",
      category: "Agents",
      keywords: ["executable", "install", "binary"],
      run: () => askSetup("path"),
    }),
    registerCommand({
      id: "agents.interrupt",
      title: "Interrupt the agent's turn",
      run: () => {
        if (current && busyAgent) void interrupt(current.id);
      },
    }),
    registerCommand({
      id: "agents.stop",
      title: "Stop the agent",
      run: () => {
        if (current && !isEnded(current.status)) void stop(current.id);
      },
    }),
  ];
  return () => {
    for (const unregister of off) unregister();
  };
});

async function openSetup(): Promise<void> {
  setupOpen = true;
  await tick();
  document.querySelector("[data-testid=claude-setup]")?.scrollIntoView?.({ block: "nearest" });
}

/** Opens the agent's setup card in the task list with the path field or the account form. */
async function askSetup(what: "path" | "account"): Promise<void> {
  selected = null;
  setupAsks[what] = true;
  await openSetup();
}

// Ask agent (the editor, a problem, the terminal): the item goes to the
// open box, the reply of the shown task or else a new task.
$effect(() => {
  const waiting = agentAsks.waiting;
  const id = project?.id;
  if (waiting.length === 0 || !id) return;
  untrack(() => {
    agentAsks.waiting = [];
    const replying = current !== null && !isEnded(current.status) && !signedOut;
    const target = replying && current ? current.id : newBox;
    if (!replying) selected = null;
    for (const what of waiting)
      drafts.add(id, target, what).catch((err: unknown) => {
        error = `Could not add it: ${text(err)}`;
      });
    void showBox(target === newBox ? () => promptField : () => replyField);
  });
});

/**
 * Shows the panel (Tasks, when Code hides the Agents column; the task, when
 * something shows over it in Tasks) and focuses the field `field` returns.
 */
async function showBox(field: () => HTMLTextAreaElement | undefined): Promise<void> {
  const agents = document.querySelector("[data-testid=agents]");
  const back = agents?.hasAttribute("data-hidden")
    ? "view.switch"
    : agents?.hasAttribute("data-covered")
      ? "view.back"
      : null;
  if (back)
    await listCommands()
      .find((c) => c.id === back)
      ?.run();
  await tick();
  field()?.focus();
}

/** From Code without the Agents column, New task goes to Tasks first, through the shell's own command. */
async function newTask(): Promise<void> {
  selected = null;
  await showBox(() => promptField);
}

function open(id: SessionId | null): void {
  selected = id;
  error = null;
  reply = "";
}

/** A file from a task: over the task in Tasks, with Back to task and Open in Code (docs/specs/tasks-window.md). */
function openFile(...args: Parameters<Workspace["openFile"]>): void {
  peekFrom("file");
  workspace.openFile(...args);
}

/** An added file has no diff to show yet (git does not track it): it opens instead. */
function showChange(file: FileChange): void {
  const id = project?.id;
  if (!id) return;
  if (file.kind === "added") openFile(file.path);
  else {
    peekFrom("diff");
    workspace.gitDiff = { project: id, path: file.path, staged: false };
  }
}

function changeText(file: FileChange): string {
  if (file.kind === "added") return "new";
  if (file.kind === "deleted") return "deleted";
  return `+${file.additions} -${file.deletions}`;
}

function workerName(id: SessionId): string | undefined {
  const role = sessions.roles.get(id);
  return role?.kind === "worker" ? role.name : undefined;
}

/** Where a session works: a worker in its copy of the project, the others in the project. */
function folder(id: SessionId): string | null {
  const role = sessions.roles.get(id);
  return role?.kind === "worker" ? role.worktree : (project?.root ?? null);
}

/** A link the person clicked in what the agent said: a web page in the browser, a project file in the editor. */
function openLink(id: SessionId, href: string): void {
  const link = chatLink(href, project?.root ?? null, folder(id));
  if (link?.kind === "web") void transport.call({ method: "open.url", params: { url: link.url } }).catch(() => {});
  else if (link?.kind === "file")
    openFile(link.path, "view", link.line ? { line: link.line, from: 0, to: 0 } : undefined);
}

/** What a working session does now: its newest tool call, in words. */
function step(id: SessionId): string | null {
  const transcript = sessions.transcripts.get(id) ?? [];
  for (let i = transcript.length - 1; i >= 0; i--) {
    const message = transcript[i];
    if (message?.kind === "tool_use")
      return describeTool(message.name, message.input, inFolder(message.call, folder(id))).action;
    if (message?.kind === "user_text") return null;
  }
  return null;
}

function chip(s: SessionInfo) {
  return rows.chip(s, list);
}

/** Tasks in the order "needs you" first; a task's workers stay under it, in their order. */
const ordered = $derived(rows.ordered(list));
/** The task row that takes Tab: the last one focused while it is listed, else the first. */
const tabStop = $derived(ordered.some((s) => s.id === rowFocus) ? rowFocus : (ordered[0]?.id ?? null));

/** A session that is done or failed can be closed; one in a turn first needs a stop. */
function closable(s: SessionInfo): boolean {
  return !isBusy(s.status) && s.status.state !== "queued";
}


function text(err: unknown): string {
  if (err instanceof CoreError) return err.error.message;
  return err instanceof Error ? err.message : String(err);
}

async function run(action: () => Promise<void>): Promise<void> {
  if (busy) return;
  busy = true;
  error = null;
  try {
    await action();
  } catch (err) {
    error = text(err);
  } finally {
    busy = false;
  }
}

/** Picks the agent for the next task in this project. */
function pickAgent(id: AgentKind): void {
  picked = id;
  if (project) rememberAgent(project.id, id);
}

/** Starts `body` with `who`, the account `use` (null: the project's) and `model`, and opens it. */
async function begin(
  body: string,
  how: TaskMode,
  use: string | null,
  context: ContextItem[] = [],
  who: AgentKind = "claude",
  attempts: AgentKind[] = [who],
  model: AgentModel | null = null,
  plan = false,
): Promise<SessionId> {
  const id = project?.id;
  if (!id) throw new Error("No project is open");
  // A task's coordinator and workers use the project's account: make it
  // the picked one before the task starts.
  if (use && use !== accounts.projectAccount) await accounts.setProject(id, use);
  // Starting can take a while (a worker's copy is made first): the person may
  // have moved on, to an approval or Reviews, by the time it answers.
  const before = document.activeElement;
  const started =
    how === "split"
      ? await sessions.startTask(id, body, context, who, model)
      : how === "own"
        ? await sessions.startAttempts(id, body, attempts, context, model, plan, repos)
        : (await sessions.start(id, body, use, how === "research" ? "research" : "direct", context, who, model, plan)).id;
  selected = started;
  await tick();
  const moved = document.activeElement !== before && document.activeElement !== document.body;
  if (!moved) replyField?.focus();
  return started;
}

async function start(): Promise<void> {
  const body = prompt.trim();
  if (!project || !body || busy || blocked || heldHere) return;
  if (drafts.unconfirmed(newBox).length > 0) {
    startError = { text: "Choose Send anyway or remove the marked item first.", setup: false };
    return;
  }
  busy = true;
  startError = null;
  try {
    const plan = offersPlan && planFirst;
    launched = await begin(
      body,
      how,
      agent === "claude" ? account : null,
      drafts.items(newBox),
      agent,
      attempting,
      model,
      plan,
    );
    hints.mark("started");
    launchedPrompt = body;
    prompt = "";
    linkedRepos = [];
    drafts.clear(newBox);
  } catch (err) {
    // A conflict (another agent already works here) is not a setup problem.
    const setup = !(err instanceof CoreError && err.error.code === "conflict");
    startError = { text: `Could not start: ${text(err)}`, setup };
  } finally {
    busy = false;
  }
}

/** Starts the signed-out session's task again with a signed-in account and closes the old one. */
function retry(old: SessionInfo, use: AccountState): Promise<void> {
  const first = sessions.transcripts.get(old.id)?.find((m) => m.kind === "user_text" && m.from === "person");
  const body = first?.kind === "user_text" ? first.text : old.title;
  const role = sessions.roles.get(old.id)?.kind;
  const how: TaskMode =
    role === "coordinator" ? "split" : role === "worker" ? "own" : old.mode === "research" ? "research" : "here";
  return run(async () => {
    await begin(body, how, use.account.id, [], old.agent, [old.agent], old.model ?? null);
    await sessions.close(old.id);
  });
}

function send(): Promise<void> {
  const id = current?.id;
  const body = reply.trim();
  if (!id || !body) return Promise.resolve();
  if (sideQuestion) {
    const question = asideQuestion(body) ?? "";
    // One at a time; @-context does not go with it.
    if (!question || asides.answering(id)) return Promise.resolve();
    // Answered beside the turn, which goes on; the session never sees it.
    reply = "";
    void asides.ask(id, question);
    return Promise.resolve();
  }
  if (drafts.unconfirmed(id).length > 0) {
    error = "Choose Send anyway or remove the marked item first.";
    return Promise.resolve();
  }
  return run(async () => {
    if (canQueue) {
      // It waits for the turn to end; picks go with the next message sent.
      await sessions.queue(id, body, drafts.items(id));
    } else {
      // The session's next message carries the picks.
      await picks.attach(id);
      await sessions.send(id, body, drafts.items(id));
    }
    reply = "";
    drafts.clear(id);
  });
}

/** A queued message back in the reply box, out of the queue. */
function editQueued(message: QueuedMessage): Promise<void> {
  const id = current?.id;
  if (!id) return Promise.resolve();
  return run(async () => {
    await sessions.unqueue(id, message.id);
    reply = reply.trim() ? `${reply.trimEnd()}\n\n${message.text}` : message.text;
    await tick();
    replyField?.focus();
  });
}

function approvePlan(id: SessionId): Promise<void> {
  return run(() => sessions.approvePlan(id));
}

function resume(): Promise<void> {
  const id = current?.id;
  const body = reply.trim();
  if (!id || !body) return Promise.resolve();
  return run(async () => {
    await sessions.resume(id, body);
    reply = "";
  });
}

/** Sessions of this project Ovra's quit cut off, which can go on where they were. */
const cutOff = $derived(list.filter((s) => s.interrupted && isEnded(s.status)));

/** Continues what the quit cut off: `id`, or all of the project's; says why any could not. */
function resumeCutOff(id?: SessionId): Promise<void> {
  const at = project?.id;
  if (!at) return Promise.resolve();
  return run(async () => {
    const left = await sessions.resumeInterrupted(at, id);
    if (left.length > 0)
      error = left.map((l) => `${sessions.name(l.session)}: ${l.reason}`).join("\n");
  });
}

/** What the person last asked, to ask again after a turn that ended in an error. */
const lastAsk = $derived.by(() => {
  const found = [...(messages ?? [])].reverse().find((m) => m.kind === "user_text" && m.from === "person");
  return found?.kind === "user_text" ? found.text : null;
});

/** Retry on the error that ended the turn: the last request again, as a reply or by resuming. */
const retryTurn = $derived.by(() => {
  const id = current?.id;
  const body = lastAsk;
  if (!id || !body || signedOut || busy) return undefined;
  if (canReply) return () => void run(() => sessions.send(id, body));
  if (current?.resumable) return () => void run(() => sessions.resume(id, body));
  return undefined;
});

function interrupt(id: SessionId): Promise<void> {
  return run(() => sessions.interrupt(id));
}

function stop(id: SessionId): Promise<void> {
  return run(() => sessions.stop(id));
}

/** Whether archiving `id` would stop parts of its task that still work: the one archive that asks first. */
function stopsWork(id: SessionId): boolean {
  return (
    sessions.roles.get(id)?.kind === "coordinator" &&
    sessions.workers(id).some((w) => isBusy(sessions.byId.get(w)?.status ?? null))
  );
}

/**
 * Archives `id` (a task takes its parts along) at once: a line under the
 * list says so, with Undo. Only a task whose parts still work asks first,
 * since stopping them is no step Undo takes back.
 */
function close(id: SessionId): Promise<void> {
  if (stopsWork(id) && confirming !== id) {
    confirming = id;
    // The question shows under the row, which may sit at the list's end.
    return tick().then(() => {
      document.querySelector("[data-testid=agents-close-confirm]")?.scrollIntoView?.({ block: "nearest" });
    });
  }
  confirming = null;
  const ids = [id, ...sessions.workers(id)].filter((s) => !sessions.closed.has(s));
  return run(async () => {
    await sessions.close(id);
    if (!sessions.closed.has(id)) return;
    if (selected === id) selected = null;
    justArchived = { id, ids };
  });
}

/** The task the person archived last, while Undo can still bring it back to the list. */
let justArchived = $state<{ id: SessionId; ids: SessionId[] } | null>(null);
const archivedLine = $derived(
  justArchived && project && sessions.closed.has(justArchived.id) && sessions.byId.get(justArchived.id)?.project === project.id
    ? justArchived
    : null,
);
// Opening a task moves on: the line is for the moment after archiving.
$effect(() => {
  if (selected !== null) untrack(() => (justArchived = null));
});

/** Brings the archived task back to the list and opens it (left unopened, a decided one would go again). */
function undoArchive(): void {
  const done = justArchived;
  if (!done) return;
  justArchived = null;
  for (const id of done.ids) sessions.reopen(id);
  open(done.id);
}

function copy(value: string): void {
  navigator.clipboard?.writeText(value).catch(() => {});
}

/**
 * Mod+Enter starts the task from anywhere in the start box, the mode menu
 * too (with the mode in focus there); the field handles its own Enter.
 */
function startOnModEnter(event: KeyboardEvent): void {
  if (!(event.code === "Enter" || event.code === "NumpadEnter") || !(event.ctrlKey || event.metaKey)) return;
  if (event.target === promptField) return;
  event.preventDefault();
  const option = event.target instanceof HTMLElement ? event.target.dataset.mode : undefined;
  if (option === "here" || option === "own" || option === "split") pickMode(option);
  if (!prompt.trim()) {
    typeFirst = true;
    promptField?.focus();
  } else if (startBlock === null) void start();
}

/** Task rows that open a transcript, in screen order: the list's arrow keys move among them. */
function rowButtons(list: Element | null): HTMLElement[] {
  return [...(list?.querySelectorAll<HTMLElement>(".row-button[data-session]") ?? [])];
}

/** Closes a row's task and keeps focus in the list, on the row that takes its place. */
async function closeRow(row: HTMLElement, id: SessionId): Promise<void> {
  const list = row.closest(".session-list");
  const at = rowButtons(list).indexOf(row);
  await close(id);
  await tick();
  if (row.isConnected) return;
  const left = rowButtons(list);
  left[Math.min(at, left.length - 1)]?.focus();
}

/** Open, Stop and Close for a task row, from Shift+F10, the Menu key or a right click. */
function rowMenu(event: KeyboardEvent | MouseEvent, s: SessionInfo): void {
  const row = event.currentTarget instanceof HTMLElement ? event.currentTarget : null;
  const entries: MenuEntry[] = [
    { label: "Open", run: () => open(s.id) },
    "separator",
    !isEnded(s.status) &&
      sessions.status(s.id) !== "Done" && {
        // A waiting session never started: stopping it takes it out of line.
        label: s.status.state === "queued" ? "Cancel" : "Stop",
        run: () => stop(s.id),
      },
    closable(s) && {
      label: stopsWork(s.id) ? "Archive…" : "Archive",
      keys: "Delete",
      danger: true,
      run: () => (row ? closeRow(row, s.id) : close(s.id)),
    },
  ];
  openContextMenu(event, entries);
}

const ROW_MOVES = new Set(["ArrowDown", "ArrowUp", "Home", "End"]);

function onRowKey(event: KeyboardEvent, s: SessionInfo): void {
  const row = event.currentTarget as HTMLElement;
  if (isMenuKey(event)) {
    rowMenu(event, s);
  } else if (event.code === "Delete" && !event.ctrlKey && !event.metaKey && !event.altKey) {
    event.preventDefault();
    if (closable(s) && !busy) void closeRow(row, s.id);
  } else if (ROW_MOVES.has(event.code)) {
    event.preventDefault();
    const rows = rowButtons(row.closest(".session-list"));
    const at = rows.indexOf(row);
    const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: rows.length - 1 }[event.code] ?? at;
    rows[Math.max(0, Math.min(to, rows.length - 1))]?.focus();
  }
}

/** Enter submits, as in Claude's own apps; Shift+Enter is a new line, and Enter that ends an IME composition is not a send. */
function submitOnEnter(event: KeyboardEvent, submit: () => Promise<void>): void {
  const composing = event.isComposing || event.keyCode === 229;
  if ((event.code === "Enter" || event.code === "NumpadEnter") && !event.shiftKey && !composing) {
    event.preventDefault();
    void submit();
  }
}

/** Working or waiting for an approval: a turn is in progress. */
const busyAgent = $derived(
  current !== null && (current.status.state === "working" || current.status.state === "waiting_for_approval"),
);
const canReply = $derived(current !== null && current.status.state === "idle");
/** A turn runs, or the agent waits to start: a reply waits in its queue. */
const canQueue = $derived(current !== null && !isEnded(current.status) && current.status.state !== "idle");
/** `/btw` is offered: the agent works and can answer from a branch of its conversation. */
const canAside = $derived(
  current !== null &&
    (current.status.state === "working" || current.status.state === "waiting_for_approval") &&
    names.info(current.agent)?.capabilities.fork === true,
);
/** The reply is a side question (`/btw …`), answered without stopping the agent. */
const sideQuestion = $derived(canAside && asideQuestion(reply) !== null);
const queueFull = $derived((current?.queue?.length ?? 0) >= MAX_QUEUED);

/**
 * Going back to an earlier turn (`docs/specs/checkpoints.md`): for direct
 * sessions only, not a task's coordinator, and while a box takes the
 * message back.
 */
const goesBack = $derived(
  current !== null &&
    current.mode === "direct" &&
    !sessions.roles.has(current.id) &&
    (!isEnded(current.status) || current.resumable),
);
/** The open session's turns that can be gone back to. */
let checkpoints = $state<{ session: SessionId; turns: Set<number> } | null>(null);
// Asked again whenever a turn ends: a new checkpoint, or an old one dropped.
$effect(() => {
  const id = goesBack ? current?.id : undefined;
  const idle = current !== null && !isBusy(current.status);
  if (!id || !idle) return;
  void messages?.length;
  void sessions.checkpoints(id).then((turns) => {
    if (current?.id === id) checkpoints = { session: id, turns };
  });
});
/** What the last go-back or its undo did, until the transcript moves on. */
let wentBack = $state<{ session: SessionId; text: string; at: number } | null>(null);
const wentBackLine = $derived(
  wentBack && current && wentBack.session === current.id && wentBack.at === (messages?.length ?? 0)
    ? wentBack.text
    : null,
);
const undone = $derived(
  current ? undoneTurns(messages ?? [], current.undone_from, current.can_undo_go_back ?? false) : null,
);

function goBack(turn: number, text: string): Promise<void> {
  const id = current?.id;
  if (!id) return Promise.resolve();
  return run(async () => {
    const { restored, conflicts } = await sessions.goBack(id, turn);
    wentBack = { session: id, text: resultText(restored, conflicts, false), at: messages?.length ?? 0 };
    // The message comes back to be edited and sent again, or cleared; a draft stays.
    if (!reply.trim()) reply = text;
    await tick();
    replyField?.focus();
  });
}

function undoGoBack(): Promise<void> {
  const id = current?.id;
  if (!id) return Promise.resolve();
  return run(async () => {
    const { restored, conflicts } = await sessions.undoGoBack(id);
    wentBack = { session: id, text: resultText(restored, conflicts, true), at: messages?.length ?? 0 };
  });
}
/** Running, or a task whose workers still run: a Done session has nothing to stop, Close ends it. */
const stoppable = $derived(current !== null && !isEnded(current.status) && sessions.status(current.id) !== "Done");
</script>

{#snippet icon(path: string)}
  <svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><path d={path} /></svg>
{/snippet}

{#snippet addContext(run: () => void)}
  <button
    type="button"
    class="quiet add-context"
    aria-label="Add context"
    title="Add a file, selection, problem or terminal output (@)"
    data-testid="add-context"
    onclick={run}><Icon name="at" small /></button
  >
{/snippet}

{#snippet confirmClose(id: SessionId)}
  {@const workers = sessions.workers(id).length}
  {@const kept = sessions.waitingInTask(id)}
  <div class="confirm" role="group" aria-label="Archive this task?" data-testid="agents-close-confirm">
    <p>
      Archive this task and its {workers === 1 ? "part" : `${workers} parts`}? Working ones stop.{kept > 0
        ? " Their changes stay in Reviews."
        : ""}
    </p>
    <span class="buttons">
      <button type="button" class="btn quiet sm" onclick={() => (confirming = null)}>Cancel</button>
      <button type="button" class="btn sm" disabled={busy} onclick={() => close(id)}>Archive</button>
    </span>
  </div>
{/snippet}

{#snippet detailPart()}
{#if current}
    <div class="detail" data-testid="agent-session">
      <div class="bar">
        <!-- "All tasks", not "Tasks": the view switch is the one button named Tasks. -->
        <button type="button" class="quiet back" onclick={() => void backToList(current.id)}
          >{@render icon("M15 18l-6-6 6-6")}All tasks</button
        >
        <span class="buttons">
          {#if busyAgent}
            <button
              type="button"
              class="btn sm"
              disabled={busy}
              title="Stops this step; you can reply"
              onclick={() => interrupt(current.id)}>Stop</button
            >
          {/if}
          {#if stoppable}
            <button
              type="button"
              class="btn sm"
              disabled={busy}
              title={sessions.roles.get(current.id)?.kind === "coordinator"
                ? "Ends the task and its parts"
                : current.status.state === "queued"
                  ? "Takes it out of line; it never starts"
                  : "Ends the session"}
              onclick={() => stop(current.id)}>{current.status.state === "queued" ? "Cancel" : "End task"}</button
            >
          {/if}
          {#if closable(current)}
            <button
              type="button"
              class="btn sm"
              disabled={busy}
              aria-label="Archive {sessions.name(current.id)}"
              title="Hides it from the list and frees its folder; its record stays on this computer"
              onclick={() => close(current.id)}>Archive</button
            >
          {/if}
        </span>
      </div>
      {#if confirming === current.id}{@render confirmClose(current.id)}{/if}
      <!-- What the session is, and what waits: it gives way (and scrolls) before the transcript does. -->
      <div class="info" class:deciding={decision !== null}>
        <div class="facts">
          <!-- Name and status share one line; the account and plan wait under Details. -->
          <div class="title-row">
            <h3 class="clamp" title={sessions.name(current.id)}>{sessions.name(current.id)}</h3>
            <p class="status" role="status" data-state={rows.tone(current)}>{sessions.status(current.id)}</p>
          </div>
          {#if current.billing?.kind === "api_key"}
            <!-- An API key bills at API prices, often not what a plan user expects: it stays in sight. -->
            <p class="line warn" data-testid="agent-billing">
              {accounts.list.length > 1 ? `${accounts.name(current.account)} · ` : ""}{billedShort(current.billing)}
            </p>
          {/if}
          <ProjectTrust line onreview={reviewTrust} />
          <div class="meta-row">
            {#if sandbox && !(sandbox.warning && cardWarns)}
              <!-- One line; what the sandbox covers, and what not, is under Details. A warning gives way
                   only to the request card in this task, which says it beside its title. -->
              <p class="line" class:security={sandbox.warning} data-testid="agent-sandbox">
                {#if sandbox.warning}<Icon name="shield-alert" small />{/if}{sandbox.text}
              </p>
            {/if}
            {#if current.usage.input_tokens + current.usage.output_tokens > 0 || current.billing || sandbox?.more || passport}
            <details class="more">
              <summary>Details</summary>
              {#if current.billing && current.billing.kind !== "api_key"}
                <p data-testid="agent-billing-more">
                  {accounts.list.length > 1 ? `${accounts.name(current.account)} · ` : ""}{billedShort(current.billing)}
                </p>
              {/if}
              {#if sandbox?.more}<p data-testid="agent-sandbox-more">{sandbox.more}</p>{/if}
              {#if gaps}<p data-testid="agent-sandbox-gaps">{gaps}</p>{/if}
              {#if current.billing}<p>{paidText(current.billing)}</p>{/if}
              {#if current.usage.input_tokens + current.usage.output_tokens > 0}
                <p data-testid="agent-usage">Total: {usageText(current.usage, current.billing)}</p>
              {/if}
              {#if passport}
                <Passport passport={passport.passport} changed={passport.changed} agent={names.name(current.agent)} />
              {/if}
            </details>
            {/if}
          </div>
        </div>
        {#if signedOut}
          {@const name = accounts.name(current.account)}
          {@const command = signInCommand(accounts.state(current.account)?.account.config_dir ?? null)}
          <div class="card signed-out" role="alert" data-testid="agent-signed-out">
            <p class="title">{name} account signed out</p>
            {#if fallback}
              <button type="button" class="btn primary" disabled={busy} onclick={() => current && retry(current, fallback)}
                >Use {fallback.account.name}</button
              >
            {/if}
            <p class="line">{fallback ? "Or sign in" : "Sign in"} from a terminal:</p>
            <p class="command">
              <code data-testid="agent-sign-in">{command}</code>
              <button type="button" class="btn quiet sm" onclick={() => copy(command)}>Copy</button>
            </p>
            <details class="more">
              <summary>Details</summary>
              <p>{signedOut}</p>
            </details>
          </div>
        {/if}
        {#if error}
          <p class="error" role="alert">{error}</p>
        {/if}
        {#if outcome || decision || kept || undoneReview}
          <!-- The task's result and the decision on it, in one place (docs/specs/task-view.md). -->
          <section class="card outcome" aria-labelledby="agent-summary-heading">
            <h4 id="agent-summary-heading" class:visually-hidden={!outcome}>Summary</h4>
            {#if outcome}<TaskSummary summary={outcome} />{/if}
            {#if waitingHere}
              {#key waitingHere.session}
                <TryIt project={waitingHere.project} session={waitingHere.session} />
              {/key}
            {/if}
            {#if decision}
              {#key decision.id}
                <TaskDecision {inbox} item={decision} onreviews={() => current && reviewOf(current.id)} />
              {/key}
            {:else if kept}
              {@const item = kept}
              <AfterKeep
                {inbox}
                {item}
                task={current.title || sessions.name(current.id)}
                onundo={() => void inbox.undoKeep(item.id)}
                onpr={() => (keptPr = item.id)}
                onnew={() => void newTask()}
              />
              {#if keptPr === item.id}
                <PrDialog {inbox} {item} onclose={() => (keptPr = null)} />
              {/if}
            {:else if undoneReview}
              {#key undoneReview.id}
                <AfterUndo {inbox} item={undoneReview} />
              {/key}
            {/if}
          </section>
        {/if}
        {#if decision || kept || undoneReview}
          <!-- Decided above. -->
        {:else if changed.length > 0}
          <!-- One agent here changes the folder itself: what it changed, each
               file's diff one press away, and where to keep or undo it. -->
          <section class="card outcome" aria-labelledby="agent-changes-heading" data-testid="agent-changes">
            {#if doneLine === current.id}
              <p class="row" data-testid="agent-done-hint">
                <span
                  >Done · Changed {changed[0]?.path}{changed.length > 1 ? ` and ${changed.length - 1} more` : ""}</span
                >
                <button type="button" class="btn sm" onclick={() => current && openReviews([current.id])}
                  >Show changes</button
                >
              </p>
            {/if}
            <h4 id="agent-changes-heading">Changed files ({changed.length})</h4>
            <ul aria-labelledby="agent-changes-heading">
              {#each changed as file (file.path)}
                <li>
                  <button type="button" class="file" onclick={() => showChange(file)}>{file.path}</button>
                  <span class="line">{changeText(file)}</span>
                </li>
              {/each}
            </ul>
            <div class="row">
              <span class="line">Already in your folder.</span>
              <button type="button" class="btn sm" onclick={() => current && openReviews([current.id])}>Review</button>
            </div>
          </section>
        {:else if report}
          <!-- A research session changes nothing: its answer is the outcome. -->
          <div class="card outcome" data-testid="agent-report">
            <span class="line">{saved ? `Saved as ${saved}` : "Research changes no files."}</span>
            <div class="row">
              {#if saved}
                <button type="button" class="btn sm" onclick={() => saved && openFile(saved, "edit")}
                  >Open</button
                >
              {:else}
                <button type="button" class="btn sm" data-testid="report-save" onclick={() => void saveReport()}
                  >Save as doc</button
                >
              {/if}
              <button type="button" class="btn sm" data-testid="report-task" onclick={() => void toTask()}
                >Turn into task</button
              >
            </div>
          </div>
        {:else if waiting > 0}
          <div class="card outcome waits" data-testid="agent-reviews">
            <span>{waiting === 1 ? "1 change waits" : `${waiting} changes wait`} for your review.</span>
            <button
              type="button"
              class="btn sm"
              onclick={() => current && reviewOf(current.id)}
              >Review</button
            >
          </div>
        {/if}
      </div>
      {#if currentTask}
        {@const questions = boards.openForPerson(currentTask).length}
        <div class="tabs" role="tablist" aria-label="Task" tabindex="-1" onkeydown={tabKeys}>
          <button
            type="button"
            role="tab"
            id="task-tab-talk"
            class="quiet"
            aria-selected={tab === "talk"}
            aria-controls="task-panel-talk"
            tabindex={tab === "talk" ? 0 : -1}
            onclick={() => (tab = "talk")}>Conversation</button
          >
          <button
            type="button"
            role="tab"
            id="task-tab-board"
            class="quiet"
            aria-selected={tab === "board"}
            aria-controls="task-panel-board"
            tabindex={tab === "board" ? 0 : -1}
            data-testid="agent-board-tab"
            onclick={() => (tab = "board")}
            >Board{questions > 0 ? ` (${questions})` : ""}{#if taskOverlaps > 0}<span
                class="overlap-mark"
                data-testid="agent-board-overlap"
              >{` · ${taskOverlaps === 1 ? "1 overlap" : `${taskOverlaps} overlaps`}`}</span
              >{/if}</button
          >
        </div>
      {/if}
      {#if currentTask && tab === "board"}
        <Board task={currentTask} id="task-panel-board" labelledby="task-tab-board" changes={taskChanges} />
      {:else}
      <div
        class="talk"
        role={currentTask ? "tabpanel" : undefined}
        id={currentTask ? "task-panel-talk" : undefined}
        aria-labelledby={currentTask ? "task-tab-talk" : undefined}
      >
      <Transcript
        messages={messages ?? []}
        agent={names.name(current.agent)}
        billing={current.billing}
        root={folder(current.id)}
        {workerName}
        status={current.status}
        stuck={current.stuck}
        partial={sessions.partial.get(current.id) ?? ""}
        onretry={retryTurn}
        denied={(use) => sessions.denied(current.id, use.name, use.input)}
        checkpoints={checkpoints?.session === current.id ? checkpoints.turns : undefined}
        goBackBlocked={isBusy(current.status) ? "Stop the agent first" : null}
        {undone}
        ongoback={goesBack ? (turn, text) => void goBack(turn, text) : undefined}
        onlink={(href) => openLink(current.id, href)}
        tail={items.length > 0 ? itemTasks : undefined}
      />
      {#snippet itemTasks()}
        <!-- Under the answer that listed the items, where the person just read them. -->
        {#key current?.id}
          <ItemTasks {items} free={freePlaces} why={itemsBlock} started={itemsStarted} onstart={(ns) => void startItems(ns)} />
        {/key}
      {/snippet}
      {#if current.terminal}
        {#key current.id}
          <AgentScreen session={current.id} ended={isEnded(current.status)} agent={names.name(current.agent)} />
        {/key}
      {/if}
      {#if wentBackLine || (goesBack && current.can_undo_go_back)}
        <div class="went-back" data-testid="go-back-result">
          {#if wentBackLine}<p>{wentBackLine}</p>{/if}
          {#if goesBack && current.can_undo_go_back}
            <button type="button" class="btn sm" disabled={busy || isBusy(current.status)} onclick={() => void undoGoBack()}
              >Undo go back</button
            >
          {/if}
        </div>
      {/if}
      <!-- The approval cards of this task, under what the agent said (approvals/place.svelte.ts). -->
      <div class="approval-slot" data-testid="approval-slot" bind:this={approvalPlace.slot}></div>
      {#if !isEnded(current.status) && !signedOut}
        {#if current.planning}
          <PlanBar working={!canReply} disabled={busy || !canReply} onapprove={() => void approvePlan(current.id)} />
        {/if}
        <QueuedMessages
          queue={current.queue ?? []}
          working={busyAgent}
          disabled={busy}
          onedit={(m) => void editQueued(m)}
          onremove={(m) => void run(() => sessions.unqueue(current.id, m.id))}
          onsendnow={() => void interrupt(current.id)}
        />
        <SideAnswers {asides} session={current.id} onlink={(href) => openLink(current.id, href)} />
        <form
          class="compose"
          onsubmit={(event) => {
            event.preventDefault();
            void send();
          }}
        >
          <label for="agent-reply" class="visually-hidden">Reply</label>
          <textarea
            id="agent-reply"
            rows="2"
            placeholder={canReply ? "Ask a follow-up" : "Write what to send after this step"}
            bind:this={replyField}
            bind:value={reply}
            oninput={() => {
              replySlash?.refresh();
              replyContext?.refresh();
            }}
            onclick={() => {
              replySlash?.refresh();
              replyContext?.refresh();
            }}
            onkeydown={(event) => {
              if (!replySlash?.keydown(event) && !replyContext?.keydown(event)) submitOnEnter(event, send);
            }}
          ></textarea>
          <SlashMenu
            bind:this={replySlash}
            field={replyField}
            bind:value={reply}
            project={current.project}
            commands={current.agent === "claude"}
            aside={canAside}
            id="agent-reply-slash"
          />
          <ContextInput
            bind:this={replyContext}
            field={replyField}
            bind:value={reply}
            project={current.project}
            target={current.id}
            extra={pageSuggestions}
            id="agent-reply-context"
          />
          {#if chips.length > 0}
            <ul class="chips" aria-label="Picked elements, sent with the reply">
              {#each chips as { pick } (pick.pick_id)}
                <li class="chip" data-testid="pick-chip" title={pick.note || pick.selector}>
                  <span>{pickLabel(pick)}</span>
                  <button
                    type="button"
                    aria-label={`Remove ${pickLabel(pick)}`}
                    onclick={() => picks.remove(current.id, pick.pick_id)}>×</button
                  >
                </li>
              {/each}
            </ul>
          {/if}
          <div class="row">
            {@render addContext(() => replyContext?.start())}
            <span class="line">{!canReply && queueFull ? `${MAX_QUEUED} messages wait already` : ""}</span>
            <button
              type="submit"
              class="btn primary lg"
              title={sideQuestion
                ? `${names.name(current.agent)} answers without stopping`
                : canQueue
                  ? `Waits until ${names.name(current.agent)} finishes this step, then sends`
                  : undefined}
              disabled={sideQuestion
                ? !asideQuestion(reply) || asides.answering(current.id)
                : busy ||
                  !(canReply || (canQueue && !queueFull)) ||
                  !reply.trim() ||
                  drafts.unconfirmed(current.id).length > 0}
              >{sideQuestion ? "Ask now" : canQueue ? "Send after this step" : "Send"}</button
            >
          </div>
        </form>
      {:else if current.resumable && !signedOut}
        {#if current.interrupted}
          <div class="cut-off" data-testid="agent-cut-off">
            <p>Stopped when Ovra closed, in the middle of a turn.</p>
            <button type="button" class="btn primary" disabled={busy} onclick={() => void resumeCutOff(current.id)}
              >Continue</button
            >
          </div>
        {/if}
        <form
          class="compose"
          onsubmit={(event) => {
            event.preventDefault();
            void resume();
          }}
        >
          <label for="agent-resume" class="visually-hidden">Resume with a message</label>
          <textarea
            id="agent-resume"
            rows="2"
            placeholder="Resume with a message"
            bind:value={reply}
            onkeydown={(event) => submitOnEnter(event, resume)}
          ></textarea>
          <div class="row">
            <span class="line"></span>
            <button type="submit" class="btn primary" disabled={busy || !reply.trim()}>Resume</button>
          </div>
        </form>
      {/if}
      </div>
      {/if}
    </div>
{/if}
{/snippet}

{#snippet sessionItems(session: SessionInfo, section?: string)}
            {@const role = sessions.roles.get(session.id)}
            {@const action = chip(session)}
            {@const parts = role?.kind === "coordinator" ? rows.progress(session.id) : null}
            {@const now = session.status.state === "working" ? step(session.id) : null}
            {@const taken = agentPrefs.showResources ? sessions.resources.get(session.id) : undefined}
            {@const disk = role?.kind === "worker" ? role.disk : null}
            <!-- Only a task's parts sit under it: a solo task in its own copy is a task. -->
            <li class:worker={role?.kind === "worker" && role.coordinator !== null}>
              <!-- One Tab stop for the list (arrows move, Delete closes, Shift+F10 opens its menu). -->
              <button
                type="button"
                class="row-button"
                data-state={rows.tone(session)}
                data-session={session.id}
                aria-current={session.id === selected ? "true" : undefined}
                title={rows.tip(session)}
                tabindex={session.id === tabStop ? 0 : -1}
                aria-keyshortcuts={closable(session) ? "Delete Shift+F10" : "Shift+F10"}
                onfocus={() => (rowFocus = session.id)}
                onkeydown={(event) => onRowKey(event, session)}
                oncontextmenu={(event) => rowMenu(event, session)}
                onclick={() => open(session.id)}
              >
                <span class="state-mark"><StatusGlyph {...rows.glyph(session, list)} /></span>
                <span class="text">
                  <span class="title">{rows.title(session)}</span>
                  {#if now}
                    <span class="state"><span class="visually-hidden">Working: </span>{now}</span>
                  {:else if !section || rows.state(session, section)}
                    <!-- In a section, not what its heading says already. -->
                    <span class="state">{section ? rows.state(session, section) : sessions.status(session.id)}</span>
                  {/if}
                  {#if taken && resourcesLine(taken)}
                    <!-- Only when asked for (Settings): what it takes of the computer; the split on hover. -->
                    <span class="taken" data-testid="agent-resources" title={resourcesTip(taken, disk)}
                      >{resourcesLine(taken)}</span
                    >
                  {/if}
                  {#if disk && agentPrefs.showResources}
                    <span class="taken" data-testid="agent-disk" title="Cloned files count in full: the real use may be less"
                      >{diskLabel(disk)}</span
                    >
                  {/if}
                  {#if parts}
                    <span class="progress" data-testid="agent-task-progress">
                      <span
                        class="meter"
                        role="progressbar"
                        aria-label="Parts done"
                        aria-valuemin={0}
                        aria-valuemax={parts.total}
                        aria-valuenow={parts.done}
                        ><i style:width="{(100 * parts.done) / parts.total}%"></i></span
                      >
                      {parts.done} of {parts.total} done
                    </span>
                  {/if}
                </span>
                {#if action}<span class="pill {action.tone}">{action.text}</span>{/if}
              </button>
              {#if closable(session)}
                <button
                  type="button"
                  class="quiet close"
                  aria-label={`Archive ${sessions.name(session.id)}`}
                  title="Archive"
                  tabindex={-1}
                  disabled={busy}
                  onclick={() => close(session.id)}>{@render icon("M6 6l12 12M18 6L6 18")}</button
                >
              {:else}
                <span class="close-space" aria-hidden="true"></span>
              {/if}
            </li>
            {#if confirming === session.id}<li class="confirm-row">{@render confirmClose(session.id)}</li>{/if}
            {#if role?.kind === "worker" && session.status.state === "preparing" && (role.setup || secretLooking(role.included).length > 0)}
              <li class="setup-row">
                <WorkerSetup session={session.id} setup={role.setup} secrets={secretLooking(role.included)} />
              </li>
            {/if}
            {#each role?.kind === "coordinator" ? (sessions.failedStarts.get(session.id) ?? []) : [] as missed (missed.name)}
              <!-- A worker that never started has no conversation: its row says why. -->
              <li class="worker" data-testid="agent-failed-start">
                <span class="row-button" data-state="failed">
                  <span class="state-mark"><StatusGlyph kind="failed" /></span>
                  <span class="text">
                    <span class="title">{missed.name}</span>
                    <span class="state" title={missed.reason}>Did not start: {missed.reason}</span>
                  </span>
                </span>
                <span class="close-space" aria-hidden="true"></span>
              </li>
            {/each}
{/snippet}

{#snippet sessionList()}
{#if focusMode.on}
  <div role="status">
    {#if away.line}<p class="away" data-testid="focus-away">
        <span>{away.line}</span>
        <button type="button" class="btn sm" onclick={() => away.dismiss()}>Got it</button>
      </p>{/if}
  </div>
{/if}
      {#if list.length === 0}
        <!-- One quiet line in the free room: the task box under it is the way in. -->
        <p class="empty" data-testid="agents-empty">Your tasks show up here.</p>
      {:else}
        {#if cutOff.length > 0}
          <div class="cut-off" data-testid="agents-cut-off">
            <p>{interruptedLine(cutOff.length)}</p>
            <button type="button" class="btn sm" disabled={busy || blocked} onclick={() => void resumeCutOff()}
              >Continue all</button
            >
          </div>
        {/if}
        {#if twoPane}
          <!-- Where a new task is written, in the list like the tasks: picked while its box is open. -->
          <button
            type="button"
            class="new-row"
            data-testid="tasks-new"
            aria-current={current ? undefined : "true"}
            aria-keyshortcuts="Meta+N Control+N"
            onclick={() => void newTask()}
            ><span class="state-mark">{@render icon("M12 5v14M5 12h14")}</span><span class="title">New task</span></button
          >
        {/if}
        <div class="session-list">
        {#if focusMode.on}
          <!-- Tasks (docs/specs/tasks-window.md): the list in sections, in the order it has anyway. -->
          {#each rows.sections(list) as section (section.name)}
            <!-- No count: the title bar's "N needs you" is the one. -->
            <h3 class="section-head" id={`tasks-${section.key}`}>{section.name}</h3>
            <ul class="sessions" aria-labelledby={`tasks-${section.key}`} data-testid={`tasks-${section.key}`}>
              {#each section.rows as session (session.id)}{@render sessionItems(session, section.key)}{/each}
            </ul>
          {/each}
        {:else}
          <ul class="sessions" aria-label="Tasks">
            {#each ordered as session (session.id)}{@render sessionItems(session)}{/each}
          </ul>
        {/if}
        </div>
      {/if}
      <!-- Archiving asks nothing: this line says where the task went, and Undo brings it back. -->
      <div role="status">
        {#if archivedLine}
          {@const info = sessions.byId.get(archivedLine.id)}
          <div class="just-archived" data-testid="agents-just-archived">
            <p>Archived “{info ? rows.title(info) : sessions.name(archivedLine.id)}”. Find it under Archived tasks.</p>
            <button type="button" class="btn sm" data-testid="agents-undo-archive" onclick={undoArchive}>Undo</button>
          </div>
        {/if}
      </div>
      {#if archived}
        <button
          type="button"
          class="quiet archived"
          title="Tasks you archived, and kept or discarded ones: open, read or continue them"
          data-testid="agents-archived"
          onclick={() => runCommand("agents.history")}>Archived tasks</button
        >
      {/if}
{/snippet}

{#snippet startExtras()}
      {#if project}<Leftovers project={project.id} />{/if}
      {#if reviewHint}
        <p class="line hint" data-testid="agents-review-hint">Changes wait in Reviews.</p>
      {/if}
      {#if error}
        <p class="error" role="alert">{error}</p>
      {/if}
      <!-- Its first two steps are the task box and the footer: it shows once a task has started. -->
      {#if list.length > 0 || hints.has("started")}
      <FirstSteps
        agent={names.name()}
        ready={usable !== undefined}
        started={list.length > 0}
        ask={asking ? () => asking && answer(asking.id) : undefined}
        asks={list.filter((s) => chip(s)?.tone === "warn").length}
        shown={approvals.pending.length > 0}
        compact
        review={reviewable ? () => reviewable && reviewOf(reviewable.id) : undefined}
        {ended}
      />
      {/if}
      <AgentSetup open={setupOpen} />
      <ProjectTrust />
{/snippet}

{#snippet startForm()}
{#if project}
    <!-- While requests wait, the box is one line, so the list and the requests keep the room; focus opens it.
         Mod+Enter from any of its controls starts the task, as from the field. -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <form
      class="compose new"
      class:folded={foldStart}
      onsubmit={(event) => {
        event.preventDefault();
        void start();
      }}
      onkeydown={startOnModEnter}
      onfocusin={() => (startFocus = true)}
      onfocusout={(event) => {
        const to = event.relatedTarget;
        if (!(to instanceof Node && event.currentTarget.contains(to))) startFocus = false;
      }}
    >
      <!-- The placeholder says it on screen; the label is for screen readers. -->
      <label for="agent-prompt" class="visually-hidden">Describe a task</label>
      <textarea
        id="agent-prompt"
        rows={foldStart ? 1 : 2}
        placeholder={setupFirst ?? (foldStart ? "New task…" : `What should ${names.name(agent)} do?`)}
        disabled={setupFirst !== null}
        data-testid={setupFirst ? "agent-setup-first" : undefined}
        bind:this={promptField}
        bind:value={prompt}
        aria-describedby="agent-mode-hint"
        oninput={() => {
          taskSlash?.refresh();
          taskContext?.refresh();
        }}
        onclick={() => {
          taskSlash?.refresh();
          taskContext?.refresh();
        }}
        onkeydown={(event) => {
          if (!taskSlash?.keydown(event) && !taskContext?.keydown(event)) submitOnEnter(event, start);
        }}
      ></textarea>
      <SlashMenu
        bind:this={taskSlash}
        field={promptField}
        bind:value={prompt}
        project={project.id}
        commands={agent === "claude"}
        id="agent-prompt-slash"
      />
      <ContextInput
        bind:this={taskContext}
        field={promptField}
        bind:value={prompt}
        project={project.id}
        target={newBox}
        id="agent-prompt-context"
      />
      {#if !foldStart}
      <div class="row">
        <!-- How the task runs: a menu button whose options say what each one means. -->
        <span class="mode-menu">
          <button
            type="button"
            class="btn lg"
            aria-haspopup="menu"
            aria-expanded={modeMenu}
            aria-controls="agent-mode-menu"
            data-testid="agent-mode"
            onclick={() => toggleModes(!modeMenu)}
            onkeydown={(event) => {
              if (event.code === "ArrowDown" || event.code === "ArrowUp") {
                event.preventDefault();
                void toggleModes(true);
              }
            }}
            >{MODES.find((m) => m.id === how)?.label}<Icon name="chevron" small /></button
          >
          {#if modeMenu}
            <div
              class="menu"
              id="agent-mode-menu"
              style:left="{menuAt.left}px"
              style:bottom="{menuAt.bottom}px"
              role="menu"
              tabindex="-1"
              aria-label="How the agent works on it"
              bind:this={modeList}
              onkeydown={onModeKey}
              onfocusout={(event) => {
                const to = event.relatedTarget;
                const toggle = document.querySelector("[data-testid=agent-mode]");
                if (!(to instanceof Node && (modeList?.contains(to) || to === toggle))) modeMenu = false;
              }}
            >
              {#each MODES.filter((m) => offered.includes(m.id)) as option (option.id)}
                <button
                  type="button"
                  role="menuitemradio"
                  data-mode={option.id}
                  aria-checked={how === option.id}
                  onclick={() => pickMode(option.id)}
                  ><span class="mark" aria-hidden="true"
                    >{#if how === option.id}<Icon name="check" small />{/if}</span
                  ><span class="name">{option.label}</span><span class="what">{option.more}</span></button
                >
              {/each}
            </div>
          {/if}
        </span>
        {@render addContext(() => taskContext?.start())}
        {#if names.startable.length > 1}
          <label class="agent-picker" data-testid="agent-picker" title="Remembered for this project">
            <span class="visually-hidden">Agent</span>
            <select value={agent} onchange={(event) => pickAgent(event.currentTarget.value as AgentKind)}>
              {#each names.startable as id (id)}
                <option value={id}>{names.name(id)}</option>
              {/each}
            </select>
          </label>
        {/if}
        {#if agent === "claude" && agentPrefs.pickModel}
          <label class="agent-picker" data-testid="model-picker" title="Remembered for this project">
            <span class="visually-hidden">Model</span>
            <select
              value={pickedModel ?? ""}
              onchange={(event) => {
                const value = event.currentTarget.value;
                pickedModel = value === "opus" || value === "sonnet" || value === "haiku" ? value : null;
                if (project) rememberModel(project.id, pickedModel);
              }}
            >
              <option value="">Default model</option>
              <option value="opus">Opus</option>
              <option value="sonnet">Sonnet</option>
              <option value="haiku">Haiku</option>
            </select>
          </label>
        {/if}
        {#if linking}
          <LinkedRepos project={project.id} bind:picked={linkedRepos} />
        {/if}
        {#if how === "own" && agentPrefs.attempts && repos.length === 0}
          <label class="agent-picker" data-testid="attempts-picker" title="Each attempt works on a separate copy">
            <span class="visually-hidden">Attempts</span>
            <select bind:value={tries}>
              <option value={1}>1 attempt</option>
              <option value={2}>2 attempts</option>
              <option value={3}>3 attempts</option>
            </select>
          </label>
        {/if}
        {#if offersPlan}
          <label class="plan-first" data-testid="plan-first" title="Shows a plan and changes no file until you OK it">
            <input type="checkbox" bind:checked={planFirst} />
            Plan first
          </label>
        {/if}
        {#if agent === "claude"}
          <AccountPicker project={project.id} bind:account />
        {/if}
        <button
          type="submit"
          class="btn primary lg"
          title={startBlock ??
            (!prompt.trim()
              ? "Type a task first"
              : atCap
                ? "Starts when an agent finishes"
                : "Enter starts · Shift+Enter: new line")}
          disabled={busy || startBlock !== null || !prompt.trim() || drafts.unconfirmed(newBox).length > 0}>Start</button
        >
      </div>
      <!-- Said once a task is being written (and read out with the field); idle, the box stays short.
           Not on focus: the box would grow under the pointer between press and release. -->
      <p class="line" class:visually-hidden={!prompt.trim()} id="agent-mode-hint">{modeHint}</p>
      {#if typeFirst}
        <p class="line warn" role="status" data-testid="agent-type-first">Type a task first.</p>
      {/if}
      {#if blocked && !setupFirst}
        <p class="blocked" role="note" data-testid="agent-account-blocked">
          <span
            >{accounts.list.length > 1 ? accounts.name(account ?? accounts.projectAccount) : names.name()} is signed out.</span
          >
          {#if usable}
            <button type="button" class="btn sm" onclick={() => (account = usable.account.id)}
              >Use {usable.account.name}</button
            >
          {/if}
        </p>
      {:else if noGit}
        <p class="blocked" role="note" data-testid="agent-needs-git">
          <span>{MODES.find((m) => m.id === how)?.label} needs git.</span>
          <button type="button" class="btn sm" onclick={() => project && setUpGit(project.id)}>Set up git</button>
        </p>
      {:else if heldHere && holder}
        <p class="blocked calm" role="note" data-testid="agent-folder-held">
          {#if isBusy(holder.status) || holder.status.state === "queued"}
            <span>"{sessions.name(holder.id)}" already works in this folder.</span>
            {#if noRepo !== project.id}<button type="button" class="btn sm" onclick={() => (mode = "split")}>Split into parts</button>{/if}
          {:else}
            <span>"{sessions.name(holder.id)}" still has this folder.</span>
            <button type="button" class="btn sm" onclick={() => holder && close(holder.id)}>Archive it</button>
          {/if}
        </p>
      {:else if atCap}
        <p class="blocked calm" role="note" data-testid="agent-at-cap">
          <span>All {capacity?.limit} agents are busy; this starts next.</span>
        </p>
      {/if}
      {/if}
      {#if startError}
        <p class="error" role="alert" data-testid="agent-start-error">
          {startError.text}{#if startError.setup}{" "}<button type="button" class="btn sm fix" onclick={openSetup}
              >Check {names.name()}</button
            >{/if}
        </p>
      {/if}
    </form>
    <!-- Who pays for the next task, always in sight; it opens the agent's setup. -->
    <p class="foot">
      <button
        type="button"
        class="btn quiet sm"
        class:warn={billingKey}
        title="{names.name(agent)}: setup, accounts, billing"
        aria-expanded={setupOpen}
        data-testid="agents-footer"
        onclick={() => (setupOpen ? (setupOpen = false) : openSetup())}>{names.name(agent)} · {billing}</button
      >
    </p>
{/if}
{/snippet}

<svelte:window
  bind:innerHeight={windowHeight}
  bind:innerWidth={windowWidth}
  onkeydown={here}
  onpointerdown={here}
  onfocus={here}
  onblur={left}
/>
<svelte:document onvisibilitychange={() => (document.visibilityState === "hidden" ? left() : here())} />

<!-- Not a landmark of its own: the column around it is "Agents and
     approvals", and Settings > Agents is a region named Agents too. -->
<section class="agents" data-testid="agents-panel">
  <header class="head">
    <h2 id="agents-heading">{focusMode.on ? "Tasks" : "Agents"}</h2>
    <!-- Nothing ran yet: "0 of 3" would only be one more thing to read. -->
    {#if capacity && (list.length > 0 || capacity.working + capacity.queued + capacity.research_working > 0)}
      <span
        class="capacity count"
        data-testid="agents-capacity"
        title="Agents working in this project, of how many may"
      >
        <!-- Parts break onto a second line whole, never cut: the Agents column can be narrow. -->
        {#each capacityParts as part, n (n)}<span class="part">{part}{n < capacityParts.length - 1 ? " ·" : ""}</span
          >{" "}{/each}
      </span>
      <span class="slots" aria-hidden="true">
        {#each { length: capacity.limit } as _, n (n)}<i class:on={n < capacity.working}></i>{/each}
      </span>
    {/if}
    <!-- Resource numbers are opt-in (Settings > Agents): they distract. -->
    {#if projectDisk && agentPrefs.showResources}
      <span class="capacity" data-testid="agents-disk" title="Disk used by this project's worktrees"
        >{diskLabel(projectDisk)}</span
      >
    {/if}
    <span class="end">
      {#if project}<Attention />{/if}
      <KeepAwakeButton />
      {#if project}
        <button
          type="button"
          class="quiet icon-only"
          title="History: past tasks of every project"
          aria-label="History"
          data-testid="agents-history"
          onclick={() => runCommand("agents.history")}
          >{@render icon("M3 12a9 9 0 1 0 3-6.7M3 4v4h4M12 7v5l3 2")}</button
        >
      {/if}
      <!-- In Tasks' two panes the list's own New task row does it. -->
      {#if current && !twoPane}
        <button
          type="button"
          class="quiet icon-only"
          title="New task"
          aria-label="New task"
          onclick={newTask}>{@render icon("M12 5v14M5 12h14")}</button
        >
      {/if}
    </span>
  </header>
  {#if unsandboxed && !current}
    <p class="no-sandbox security" role="note" data-testid="agents-no-sandbox">
      <Icon name="shield-alert" small />{unsandboxed}
    </p>
  {/if}

  {#if !project}
    <p class="intro">Open a project to start an agent.</p>
  {:else if twoPane}
    <!-- Tasks (docs/specs/tasks-window.md): the list beside the open task, or beside the box for a new one. -->
    <div class="panes" class:three={threePane}>
      <div class="scroll list-pane">{@render sessionList()}</div>
      <div class="task-pane" class:start={!current}>
        {#if current}
          {@render detailPart()}
        {:else}
          <!-- One line when tasks need you, not their cards: the list beside stays put (approvals/place.svelte.ts). -->
          <div class="start-slot" data-testid="approval-start-slot" bind:this={approvalPlace.start}></div>
          <div class="scroll">{@render startExtras()}</div>
          {@render startForm()}
        {/if}
      </div>
      {#if threePane}
        <aside class="scroll changes-pane" aria-labelledby="task-changes-heading" data-testid="task-changes">
          <h3 class="section-head" id="task-changes-heading">Changes<span class="n">{taskFiles.length}</span></h3>
          {#if stepScoped}
            <div class="step-scope"><StepScope {inbox} /></div>
          {/if}
          <ul>
            {#each taskFiles as file (file.key)}
              <li>
                <button type="button" class="file" title={file.path} onclick={file.open}
                  ><span class="name">{file.path.split("/").at(-1)}</span><span class="meta">{file.meta}</span></button
                >
              </li>
            {/each}
          </ul>
        </aside>
      {/if}
    </div>
  {:else if current}
    {@render detailPart()}
  {:else}
    <div class="scroll">
      {@render sessionList()}
      {@render startExtras()}
    </div>
    {@render startForm()}
  {/if}
</section>

<style>
  .agents {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
    background: var(--s1);
  }
  .head {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--sp-2);
    min-height: 44px;
    padding: var(--sp-2) var(--sp-2) var(--sp-1) var(--sp-4);
  }
  h2 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
  }
  /* The bars give way first, then the words; the buttons at the end always stay in view. */
  .capacity {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: var(--fs-ui);
    color: var(--text-2);
    white-space: nowrap;
  }
  .capacity.count {
    white-space: normal;
  }
  .count .part {
    white-space: nowrap;
  }
  .slots {
    display: inline-flex;
    flex: 0 1000 auto;
    min-width: 0;
    overflow: hidden;
    gap: var(--sp-1);
  }
  .slots i {
    flex: none;
    width: 14px;
    height: 4px;
    border-radius: 2px;
    background: var(--s4);
  }
  .slots i.on {
    background: var(--accent);
  }
  /* New task and the shell's buttons share the header's end. */
  .end {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
    margin-left: auto;
  }
  .icon-only {
    width: 28px;
    padding: 0;
    justify-content: center;
  }
  p {
    margin: 0;
  }
  .intro {
    padding: var(--sp-2) var(--sp-4);
    color: var(--text-2);
  }
  .archived {
    align-self: flex-start;
    margin: var(--sp-2) var(--sp-3);
    color: var(--text-2);
    font-size: var(--fs-ui-sm);
  }
  .empty {
    margin: auto 0;
    padding: var(--sp-6) var(--sp-4);
    text-align: center;
    color: var(--text-2);
  }
  .line,
  .status {
    font-size: var(--fs-ui);
    color: var(--text-2);
    overflow-wrap: anywhere;
  }
  .warn {
    color: var(--warn);
  }
  .error {
    margin: 0 var(--sp-4) var(--sp-2);
    font-size: var(--fs-ui);
    color: var(--danger);
  }
  .compose .error {
    margin: 0;
  }
  .icon {
    width: 15px;
    height: 15px;
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  /* Buttons: one filled action per view, the rest quiet. */
  button {
    font: inherit;
    color: var(--text);
    background: none;
    border: none;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  button:not(.btn):disabled {
    opacity: 0.5;
    cursor: default;
  }
  /* A primary that cannot be used is plainly a disabled button, not a pale accent one. */
  .quiet {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-2);
    height: var(--ctl);
    padding: 0 var(--sp-2);
    font-size: var(--fs-ui);
    color: var(--text-2);
  }

  /* A task's Conversation and Board */
  .tabs {
    display: flex;
    gap: 2px;
    padding: 0 var(--sp-4) var(--sp-2);
  }
  .overlap-mark {
    color: var(--warn);
  }
  .tabs button {
    height: var(--ctl-sm);
    padding: 0 var(--sp-2);
    font-size: var(--fs-ui);
  }
  /* The conversation keeps the detail's own layout. */
  .talk,
  .approval-slot,
  .start-slot {
    display: contents;
  }
  .tabs [aria-selected="true"] {
    color: var(--text);
    background: var(--s3);
  }

  /* The list */
  .scroll {
    flex: 1;
    min-height: 72px;
    overflow-y: auto;
    padding: 0 var(--sp-2) var(--sp-2);
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  .sessions {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .sessions li {
    position: relative;
    display: flex;
    align-items: flex-start;
    border-radius: var(--r-md);
  }
  .sessions li:hover {
    background: var(--s2);
  }
  /* The open task, or the new-task box, is the picked row: the pane beside it shows it. */
  .sessions li:has(> .row-button[aria-current="true"]),
  .new-row[aria-current="true"] {
    background: var(--sel);
  }
  .new-row {
    display: grid;
    grid-template-columns: 16px 1fr;
    align-items: center;
    column-gap: var(--sp-2);
    width: 100%;
    margin-bottom: var(--sp-1);
    padding: var(--sp-3);
    text-align: left;
    font-weight: 500;
    border-radius: var(--r-md);
  }
  .new-row:not([aria-current]):hover {
    background: var(--s2);
  }
  .new-row .state-mark :global(svg) {
    width: 14px;
    height: 14px;
  }
  .sessions li.worker {
    margin-left: var(--sp-5);
  }
  /* A preparing worker's setup sits under its row, indented like it. */
  .sessions li.setup-row {
    display: block;
    margin: -2px 0 0 var(--sp-5);
  }
  .sessions li.setup-row:hover {
    background: none;
  }
  .row-button {
    flex: 1;
    min-width: 0;
    display: grid;
    grid-template-columns: 16px 1fr auto;
    align-items: start;
    column-gap: var(--sp-2);
    padding: var(--sp-3);
    text-align: left;
    border-radius: var(--r-md);
  }
  /* The status glyph, centred on the title's line. */
  .state-mark {
    display: flex;
    align-items: center;
    justify-content: center;
    height: 20px;
  }
  .text {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  /* Up to two lines: a task's name is how the person finds it. */
  .title {
    font-weight: 500;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    overflow-wrap: anywhere;
  }
  .state {
    font-size: var(--fs-ui);
    color: var(--text-2);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  [data-state="failed"] .state {
    color: var(--danger);
  }
  [data-state="waiting_for_approval"] .state {
    color: var(--warn);
  }
  .pill {
    display: inline-flex;
    align-items: center;
    height: 22px;
    padding: 0 var(--sp-2);
    border-radius: var(--radius-sm);
    font-size: var(--fs-ui-sm);
    font-weight: 500;
    white-space: nowrap;
  }
  .pill.warn {
    color: var(--warn);
    background: var(--warn-soft);
  }
  .pill.ok {
    color: var(--ok);
    background: var(--ok-soft);
  }
  .hint {
    padding: 0 var(--sp-2);
  }
  .no-sandbox {
    flex: none;
    padding: 0 var(--sp-4) var(--sp-2);
    font-size: var(--fs-ui);
  }
  /* A security fact: full-strength text with a shield, apart from the
     yellow of "Needs you". */
  .security {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    color: var(--text);
    font-weight: 500;
  }
  .taken {
    font-size: var(--fs-ui-sm);
    color: var(--text-3);
    font-variant-numeric: tabular-nums;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .progress {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    margin-top: 2px;
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .meter {
    flex: 1;
    max-width: 120px;
    height: 4px;
    overflow: hidden;
    border-radius: 2px;
    background: var(--s4);
  }
  .meter i {
    display: block;
    height: 100%;
    background: var(--ok);
  }
  /* Close has its own column, so it never covers a pill; it shows on
     hover or focus (always without hover). */
  .close,
  .close-space {
    flex: none;
    width: 28px;
    margin: var(--sp-2) var(--sp-1) 0 0;
  }
  .close {
    padding: 0;
    justify-content: center;
    opacity: 0;
  }
  .sessions li:hover .close,
  .sessions li:focus-within .close {
    opacity: 1;
  }
  @media (hover: none) {
    .close {
      opacity: 1;
    }
  }
  .confirm {
    margin: 0 var(--sp-2) var(--sp-2);
    padding: var(--sp-3) var(--sp-3);
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    font-size: var(--fs-ui);
    background: var(--s2);
    border-radius: var(--radius);
  }
  .sessions .confirm {
    flex: 1;
    margin: 0;
  }
  .confirm .buttons {
    justify-content: flex-end;
  }
  .cut-off {
    margin: 0 var(--sp-4) var(--sp-2);
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .just-archived {
    margin: var(--sp-2) var(--sp-3) 0;
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .just-archived p {
    flex: 1;
    min-width: 0;
    margin: 0;
  }
  .cut-off p {
    flex: 1;
    min-width: 0;
    margin: 0;
  }
  .went-back {
    margin: 0 var(--sp-4) var(--sp-1);
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .went-back p {
    flex: 1;
    min-width: 0;
    margin: 0;
    overflow-wrap: anywhere;
  }

  /* One session */
  .detail {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  /* Tasks: the list on the left, the open task (or the box for a new one) in a readable column. */
  .panes {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(240px, 340px) minmax(0, 1fr);
  }
  .panes.three {
    grid-template-columns: minmax(240px, 340px) minmax(0, 1fr) minmax(220px, 280px);
  }
  .changes-pane {
    padding-top: var(--sp-1);
    border-left: 1px solid var(--separator);
  }
  .step-scope {
    padding: 0 var(--sp-2) var(--sp-2);
  }
  .changes-pane ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .changes-pane .file {
    display: flex;
    gap: var(--sp-2);
    width: 100%;
    min-height: var(--ctl-sm);
    padding: 0 var(--sp-2);
    font: inherit;
    color: var(--text);
    text-align: left;
    background: none;
    border: 0;
    border-radius: var(--r-control);
    cursor: default;
  }
  .changes-pane .file:hover {
    background: var(--s3);
  }
  .changes-pane .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--mono);
  }
  .changes-pane .meta {
    flex: none;
    color: var(--text-2);
    font-variant-numeric: tabular-nums;
  }
  .section-head {
    display: flex;
    gap: var(--sp-2);
    margin: var(--sp-3) var(--sp-2) 2px;
    font-size: var(--fs-ui-sm);
    font-weight: 600;
    color: var(--text-2);
  }
  .section-head:first-child {
    margin-top: 2px;
  }
  .section-head .n {
    font-weight: 400;
  }
  .list-pane {
    padding-top: var(--sp-1);
    border-right: 1px solid var(--separator);
  }
  .away {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    margin: 0;
    padding: var(--sp-2) var(--sp-2) var(--sp-2) var(--sp-3);
    border-radius: var(--r-lg);
    background: var(--s2);
  }
  .away span {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .task-pane {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    /* About 80 characters a line in what the agent says: long lines tire the eye. */
    width: min(100%, 720px);
    justify-self: center;
  }
  /* No task open: the box for a new one in the middle, with what it needs to say above it. */
  .task-pane.start {
    justify-content: center;
    padding-bottom: 12vh;
    overflow-y: auto;
  }
  /* Only what is above the box gives way (and scrolls): the box keeps its height, and in a
     very short window the pane scrolls as one. */
  .task-pane.start > .scroll {
    flex: 0 1 auto;
    min-height: 0;
  }
  .task-pane.start > .compose.new {
    flex-shrink: 0;
  }
  .info {
    flex: 0 1 auto;
    max-height: 45%;
    min-height: 0;
    overflow-y: auto;
  }
  /* A decision waits: it gets most of the room, the conversation stays below it. */
  .info.deciding {
    max-height: 65%;
  }
  /* A short window (zoomed in, small; below ROOMY_PX): the bar, the reply box
     and the transcript's least height leave the info next to no room, so a
     focused Keep changes sat in a box too short to show it, under the bar and
     the transcript. The task scrolls as one instead, and focus brings any
     control fully into view. */
  @media (max-height: 559px) {
    .detail {
      overflow-y: auto;
    }
    .info,
    .info.deciding {
      flex: none;
      max-height: none;
      overflow: visible;
    }
  }
  .bar {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: space-between;
    padding: 0 var(--sp-2);
  }
  .buttons {
    display: flex;
    gap: var(--btn-gap);
  }
  .facts {
    padding: 2px var(--sp-4) var(--sp-2);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .title-row {
    display: flex;
    align-items: baseline;
    gap: var(--sp-2);
    min-width: 0;
  }
  .title-row h3 {
    flex: 0 1 auto;
    min-width: 0;
  }
  .title-row .status {
    flex: none;
  }
  /* The sandbox line and Details share a row; opened, Details takes the full width below. */
  .meta-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    column-gap: var(--sp-3);
    row-gap: 2px;
    min-width: 0;
  }
  .meta-row > .line {
    min-width: 0;
  }
  .meta-row > .more[open] {
    flex-basis: 100%;
  }
  h3 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  /* The title is the task's first line: one line here, whole on hover. */
  h3.clamp {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .status[data-state="failed"] {
    color: var(--danger);
  }
  .status[data-state="waiting_for_approval"] {
    color: var(--warn);
  }
  .more summary {
    width: fit-content;
    font-size: var(--fs-ui);
    color: var(--text-2);
    cursor: pointer;
  }
  .more p {
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .card {
    margin: 0 var(--sp-2) var(--sp-2);
    padding: var(--sp-3);
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--sp-2);
    background: var(--s2);
    border-radius: var(--radius);
  }
  /* In line with the other cards: text on the left, a button that looks like one on the right. */
  .card.waits {
    flex-direction: row;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
  }
  .signed-out .title {
    font-weight: 600;
    color: var(--warn);
  }
  .command {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    max-width: 100%;
  }
  code {
    min-width: 0;
    padding: var(--sp-1) var(--sp-2);
    font-size: var(--fs-ui);
    background: var(--s3);
    border-radius: var(--radius-sm);
    user-select: all;
    overflow-wrap: anywhere;
  }
  /* The decision's file list and diffs take the card's width, not their text's. */
  .outcome > :global([data-testid="task-decision"]) {
    align-self: stretch;
  }
  .outcome h4 {
    margin: 0;
    font-size: var(--fs-ui);
    font-weight: 600;
  }
  .outcome ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .outcome li {
    display: flex;
    align-items: baseline;
    gap: var(--sp-2);
  }
  .file {
    padding: 0;
    color: var(--accent);
    text-align: left;
    overflow-wrap: anywhere;
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-2);
    width: 100%;
  }

  /* Text boxes: the start box and the reply box */
  .compose {
    flex: none;
    margin: var(--sp-2);
    padding: var(--sp-3);
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    background: var(--s2);
    border-radius: var(--r-lg);
  }
  /* The field looks like one (an input's --s3), so it is clear where to type;
     the label, the field, the controls and the hint share the box's left edge. */
  textarea {
    font: inherit;
    color: var(--text);
    background: var(--s3);
    border: none;
    border-radius: var(--radius-sm);
    resize: none;
    padding: var(--sp-2) var(--sp-3);
  }
  textarea:focus-visible {
    outline: none;
  }
  /* Off until the agent is set up: flat, and the placeholder that says why stays readable. */
  textarea:disabled {
    background: var(--s2);
    cursor: not-allowed;
  }
  textarea:disabled::placeholder {
    color: var(--text-2);
  }
  /* While this task's request waits, the empty reply box is one line: the
     decision keeps the room. Not tied to focus: a box that shrank as focus
     left it would move the card's buttons under the pointer. */
  .detail:has(:global(.approvals.has-cards)) .compose textarea:placeholder-shown {
    height: calc(1lh + 12px);
  }
  /* The start box gives way last: the list keeps a few rows, and in a short
     column the box scrolls on its own rather than falling under the edge. */
  .compose.new {
    flex: 0 1 auto;
    min-height: 0;
    overflow-y: auto;
  }
  .compose.new.folded {
    padding: var(--sp-2) var(--sp-3);
  }
  .compose:focus-within {
    box-shadow: 0 0 0 2px var(--accent-soft);
  }
  /* Typing goes into the box: its ring is the thin one every text field has (3:1 or more). */
  .compose:has(textarea:focus-visible) {
    box-shadow: 0 0 0 1px var(--accent);
  }
  .compose .row {
    flex-wrap: wrap;
    justify-content: flex-start;
    gap: var(--btn-gap);
  }
  /* The reply box's hint shares the row with its buttons, in one line. */
  .compose .row > .line {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font-size: var(--fs-ui-sm);
    color: var(--text-2);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  /* The start box's controls are boxes of one height, like the account picker. */
  .add-context {
    width: 28px;
    padding: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .compose .row .primary {
    margin-left: auto;
  }
  .compose.new .add-context {
    width: var(--control-h);
  }
  .mode-menu {
    position: relative;
  }
  .menu {
    position: fixed;
    z-index: 20;
    width: max-content;
    max-width: 280px;
    padding: var(--sp-2);
    display: flex;
    flex-direction: column;
    gap: 2px;
    background: var(--s4);
    border-radius: var(--radius-lg);
    box-shadow: var(--card-shadow);
  }
  /* docs/design/components.md, "Menus": a quiet tint under the pointer, an
     inset ring for the keyboard (inside the item, so nothing clips it) and a
     check beside the chosen mode. */
  .menu button {
    display: grid;
    grid-template-columns: 16px 1fr;
    column-gap: var(--sp-2);
    row-gap: 2px;
    padding: var(--sp-2) var(--sp-3) var(--sp-2) var(--sp-2);
    text-align: left;
    color: var(--text);
    background: transparent;
    border: 0;
    border-radius: var(--r-control);
  }
  .menu button:hover {
    background: var(--sel-focus);
  }
  .menu button:focus {
    outline: none;
  }
  .menu button:focus-visible {
    background: var(--sel-focus);
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .menu .mark {
    grid-row: 1 / span 2;
    display: flex;
    align-items: center;
    color: var(--accent);
  }
  .menu .name {
    font-weight: 500;
  }
  .menu .what {
    grid-column: 2;
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  /* On the tint, --text-2 falls under 4.5:1. */
  .menu button:is(:hover, :focus-visible) .what {
    color: var(--text);
  }
  /* Its text starts where the start box's content does (8 px margin + 10 px padding). */
  .foot {
    flex: none;
    margin: calc(-1 * var(--sp-1)) var(--sp-2) var(--sp-2);
  }
  .foot .warn {
    color: var(--warn);
  }
  .blocked {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-2);
    font-size: var(--fs-ui);
    color: var(--warn);
  }
  /* Its action keeps to one line; the reason wraps beside it. */
  .blocked button {
    flex: none;
    white-space: nowrap;
  }
  .fix {
    color: var(--text-2);
  }
  /* Busy agents are no fault: the reason reads as plain text. */
  .blocked.calm {
    color: var(--text-2);
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .chip {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
    max-width: 100%;
    padding: 0 0 0 var(--sp-2);
    font-size: var(--fs-ui);
    color: var(--ok);
    background: var(--ok-soft);
    border-radius: var(--r-control);
  }
  .chip span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chip button {
    padding: 0 var(--sp-2);
    color: inherit;
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  @media (forced-colors: active) {
    .compose,
    .card,
    .pill {
      border: 1px solid CanvasText;
    }
    /* Forced colors drop the box's ring (a box-shadow): an outline shows instead. */
    .compose:has(textarea:focus-visible) {
      outline: 2px solid Highlight;
      outline-offset: 1px;
    }
    .close {
      opacity: 1;
    }
  }
  .agent-picker {
    min-width: 0;
  }
  .plan-first {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
    font-size: var(--fs-ui);
    color: var(--text-2);
    white-space: nowrap;
  }
  .agent-picker select {
    max-width: 100%;
    height: var(--ctl-lg);
    padding: 0 var(--sp-2);
    font: inherit;
    font-size: var(--fs-ui);
    color: var(--text-2);
    background: var(--s3);
    border: none;
    border-radius: var(--r-control);
  }
  @media (forced-colors: active) {
    .agent-picker select {
      border: 1px solid ButtonText;
    }
  }
</style>
