<script lang="ts">
// Reviews, a main-area view: agents' changes waiting for a person. The
// title bar's Reviews button (and Mod+Shift+R, Alt+Shift+R in a browser
// tab) opens it on the project's review items, grouped by task, with the
// chosen one's files and, beside them, that file's diff. Mounted while
// closed too, so it keeps the choice, the drafts and agents' asks.
// Keep, discard and comment are always a person's press; nothing here
// keeps or merges on its own. Keys: arrows move in a list, N / P move
// between changes in the diff, Mod+Enter sends a comment, Escape closes
// (after leaving the discard step or the comment field).
import { tick, untrack } from "svelte";
import { providers } from "../agents/providers.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { isEnded } from "../agents/status";
import { sessionSummary } from "../agents/summary";
import TaskSummary from "../agents/TaskSummary.svelte";
import { RULES_FILE, rememberRule } from "../catalog/teach";
import { registerCommand } from "../keys/commands";
import { registerContextKeys } from "../keys/context-keys";
import { formatShortcut, isApple } from "../keys/shortcut";
import type { FileChange, Hunk, LineComment, ReviewId, ReviewItem, SessionId } from "../lib/protocol";
import { useOvra } from "../shell/context";
import EmptyState from "../shell/EmptyState.svelte";
import Icon from "../shell/Icon.svelte";
import { mainView } from "../shell/main-view.svelte";
import ViewFrame from "../shell/ViewFrame.svelte";
import PatchView from "../viewers/PatchView.svelte";
import AfterKeep from "./AfterKeep.svelte";
import AgentShots from "./AgentShots.svelte";
import BehindNotice from "./BehindNotice.svelte";
import {
  approveDetail,
  approveHint,
  attemptsLeft,
  canRunAgain,
  checkText,
  defaultCommitMessage,
  fileMarkers,
  fileName,
  fileSummary,
  gitTag,
  gitWarning,
  itemSummary,
  itemTitle,
  keptElsewhere,
  keptFirst,
  notCopiedHint,
  othersOf,
  PROTECTED_MARKER,
  plainLog,
  protectedHint,
  protectedReason,
  protectedTag,
  rejectHint,
  STATE_LABEL,
  sharedFiles,
  sharedHint,
  shortTitle,
  taskOf,
  workerName,
} from "./describe";
import ExplainCard from "./ExplainCard.svelte";
import { Explainer } from "./explain.svelte";
import HunkDiff from "./HunkDiff.svelte";
import { commentsAfterDiscard } from "./hunks";
import { REVIEWS_KEYS } from "./keys";
import LookCloser from "./LookCloser.svelte";
import { handleOpenFor } from "./open";
import PrDialog from "./PrDialog.svelte";
import PrPanel from "./PrPanel.svelte";
import { ProtectedLooks } from "./protected.svelte";
import { canOpenPr } from "./pull-request";
import { Reading } from "./reading.svelte";
import { keepAllWaits, repoLine, repoTag, sameRepo, taskParts } from "./repos";
import { message as errorText, type Outcome, type ReviewInbox } from "./reviews.svelte";
import { byRisk, riskReason } from "./risk";
import SecondOpinion from "./SecondOpinion.svelte";
import StepScope from "./StepScope.svelte";
import { type Opinion, opinionPrompt, readOpinion } from "./second-opinion";
import { fileSteps, stepOf } from "./steps";

/** The shell's inbox, shared with the title bar's Reviews button. */
let { inbox }: { inbox: ReviewInbox } = $props();
const { transport, workspace } = useOvra();
const sessions = agentSessions(transport);
// svelte-ignore state_referenced_locally
const explainer = new Explainer(transport, (id, path) => inbox.diff(id, path));
$effect(() => () => explainer.dispose());
// svelte-ignore state_referenced_locally
const opinions = new Reading<Opinion>(transport, (id, path) => inbox.diff(id, path), {
  prompt: opinionPrompt,
  read: readOpinion,
  inFolder: true,
});
$effect(() => () => opinions.dispose());
const names = providers(transport);
const modEnter = formatShortcut("Mod+Enter", isApple());

const opened = $derived(mainView.current === "reviews");
let selectedId = $state<ReviewId | null>(null);
let selectedPath = $state<string | null>(null);
let diff = $state<{ key: string; patch: string | null; fingerprint: string | null; error: string | null } | null>(null);
let commit = $state(false);
let commitMessage = $state("");
let confirmingReject = $state(false);
let comment = $state("");
/** Ask for changes was pressed: the comment box shows. It shows anyway while a draft waits. */
let asking = $state(false);
/** The More choices under the decision: commit, pull request, bring in project changes. */
let moreOpen = $state(false);
/** Remember this: the sent comment is also added to the project's AGENTS.md as a rule. */
let remember = $state(false);
/** Unsent comments of the items not selected now, by item. */
const drafts = new Map<ReviewId, string>();
/** Comments on lines of the selected item, sent with the next comment. */
let lineComments = $state<LineComment[]>([]);
/** Unsent line comments of the items not selected now, by item. */
const lineDrafts = new Map<ReviewId, LineComment[]>();
let announcement = $state("");
/** Approve was stopped because the diff shown was older than the item. */
let staleDiff = $state(false);
/** The items agents asked to show since the inbox was last open. */
let askedFor: ReviewId[] = [];
/** Which protected files the person looked at, and the tick that includes a worker's. */
const looks = new ProtectedLooks();
let dialog = $state<HTMLElement>();
/** The item whose "Open pull request" dialog is open. */
let prFor = $state<ReviewId | null>(null);

const item = $derived(inbox.items.find((i) => i.id === selectedId) ?? null);
/** Project names, for the items of a task across repositories (`docs/specs/multi-repo.md`). */
let projectNames = $state(new Map<string, string>());
$effect(() => {
  const wanted = inbox.items.flatMap((i) => i.task_repos ?? []);
  if (wanted.every((id) => untrack(() => projectNames.has(id)))) return;
  let live = true;
  transport
    .call({ method: "projects.list" })
    .then(({ data }) => {
      if (live) projectNames = new Map(data.map((p) => [p.id, p.name]));
    })
    .catch(() => {
      // Without names the ids show.
    });
  return () => {
    live = false;
  };
});
const repoName = (id: string) => projectNames.get(id) ?? id;
const file = $derived(item?.files.find((f) => f.path === selectedPath) ?? null);
/** The item's files, those most worth a careful look first. */
/** Changes shows only the item's last step: what its latest turn changed. */
const stepView = $derived(item ? inbox.inLastStep(item) : false);
/** The files listed: the last step's (undefined while they load), else all. */
const listed = $derived(item ? inbox.filesOf(item) : []);
const others = $derived(new Set(item ? othersOf(item).map((f) => f.path) : []));
const ordered = $derived(byRisk((listed ?? []).filter((f) => !others.has(f.path))));
const otherFiles = $derived(byRisk((listed ?? []).filter((f) => others.has(f.path))));
const othersLabel = $derived(
  `${otherFiles.length === 1 ? "1 more file" : `${otherFiles.length} more files`} changed outside the agent's tools`,
);
/** The agent's calls that edited the selected file: each part of its diff names the one that wrote it. */
const steps = $derived(
  item && selectedPath ? fileSteps(sessions.transcripts.get(item.session) ?? [], selectedPath) : [],
);
/** The item's outcome in three lines: from its summary, else from its agent's last answer. */
const brief = $derived(item ? sessionSummary(item, sessions.transcripts.get(item.session)) : null);
$effect(() => {
  const at = item;
  if (!at || sessions.transcripts.has(at.session)) return;
  // Without a summary, the agent's last answer may hold it; the diff's parts
  // name the steps that wrote them. A failed load only costs those.
  untrack(() => void sessions.loadTranscript(at.session).catch(() => {}));
});
const shared = $derived(item ? sharedFiles(item, sameRepo(item, inbox.items)) : new Set<string>());
const sharedText = $derived(
  item ? sharedHint(item, sameRepo(item, inbox.items), (o) => sessions.name(o.session)) : null,
);
/** Files not copied because another worker's version was kept first, with that worker's name. */
const keptFrom = $derived(
  new Map(
    [...(item ? keptElsewhere(item, sameRepo(item, inbox.items)) : [])].map(([path, o]) => [
      path,
      workerName(sessions.name(o.session)),
    ]),
  ),
);
/** Files of the open item whose version another worker's item already copied, with that worker's name. */
const keptBefore = $derived(
  new Map(
    [...(item ? keptFirst(item, sameRepo(item, inbox.items)) : [])].map(([path, o]) => [
      path,
      workerName(sessions.name(o.session)),
    ]),
  ),
);
const protectedText = $derived(item ? protectedHint(item) : null);
const gitText = $derived(item ? gitWarning(item) : null);
const busy = $derived(item ? inbox.busy.includes(item.id) : false);
/** The agent's plain words on the selected file, once "Explain" has them. */
const fileExplained = $derived.by(() => {
  const state = item ? explainer.state(item.id) : null;
  return state?.kind === "done" && file ? (state.result.files[file.path] ?? null) : null;
});
/** The list, newest first as the core sends it, a task's workers under the task's name once. */
const groups = $derived.by(() => {
  const out: { task: string | null; items: ReviewItem[] }[] = [];
  for (const review of inbox.items) {
    const task = taskOf(review, sessions.name(review.session));
    const last = out.at(-1);
    // Attempts at one task stay together, even with other items between them.
    const others = sessions.attempts(review.session);
    const tried = others.length > 0 ? out.find((g) => g.items.some((i) => others.includes(i.session))) : undefined;
    // One session's items in several repositories stay together too.
    const repos = review.task_repos?.length
      ? out.find((g) => g.items.some((i) => i.session === review.session))
      : undefined;
    if (repos) repos.items.push(review);
    else if (tried) tried.items.push(review);
    else if (last && task !== null && last.task === task) last.items.push(review);
    else out.push({ task, items: [review] });
  }
  return out;
});
const outcome = $derived(inbox.outcome && inbox.outcome.id === item?.id ? inbox.outcome : null);
/** The item just kept, while its keep can be undone and another item is shown: one line offers the undo. */
const lastKept = $derived.by(() => {
  const last = inbox.outcome;
  if (last?.action !== "approved" || last.id === item?.id) return null;
  return inbox.items.find((i) => i.id === last.id && i.can_undo_keep) ?? null;
});
/** The item is one of several attempts at one task: which was kept, which are left. */
const attempts = $derived(
  item
    ? attemptsLeft(item, sessions.attempts(item.session), inbox.items, (s) => {
        const status = sessions.byId.get(s)?.status;
        return status === undefined || isEnded(status);
      })
    : null,
);
let discarding = $state(false);

/** Discards every attempt but the kept one: their changes, and the agents that still run. */
async function discardRest(rest: readonly SessionId[]): Promise<void> {
  if (discarding) return;
  discarding = true;
  try {
    for (const session of rest) {
      const open = inbox.items.find((i) => i.session === session && (i.state === "open" || i.state === "published"));
      if (open && !(await inbox.reject(open.id))) return;
      const status = sessions.byId.get(session)?.status;
      if (status && !isEnded(status)) await sessions.stop(session).catch(() => {});
    }
    announcement = rest.length === 1 ? "Discarded the other attempt." : `Discarded the other ${rest.length} attempts.`;
  } finally {
    discarding = false;
  }
}
/** The item whose check log is open, and the log as last read. */
let logFor = $state<ReviewId | null>(null);
let checkLog = $state<string | null>(null);
const logOpen = $derived(item !== null && logFor === item.id && item.check !== undefined);
$effect(() => {
  // Read again whenever the core says an item changed, while it is open.
  const id = logOpen ? logFor : null;
  void inbox.changes;
  void item?.check?.state;
  if (id === null) return;
  let live = true;
  inbox
    .checkLog(id)
    .then((lines) => {
      if (live) checkLog = lines.length > 0 ? plainLog(lines) : "No output yet.";
    })
    .catch((e: unknown) => {
      if (live) checkLog = errorText(e);
    });
  return () => {
    live = false;
  };
});
const diffKey = $derived(
  item && file ? `${item.id}\n${file.path}\n${stepView ? "step" : "all"}\n${inbox.changes}` : null,
);
const keptHere = $derived(item && file ? inbox.keptIn(item.id, file.path) : new Set<string>());
/** Whether the selected file's parts can be discarded, or why not. */
const discardable = $derived.by((): true | string => {
  if (!item || !file) return "";
  if (file.kind === "renamed") return "A renamed file is kept or discarded with the whole review.";
  if (item.mode === "direct" && file.by !== "agent")
    return "This file was changed outside the agent too, so its parts are not discarded here: edit it yourself.";
  return true;
});

function toggleKept(key: string): void {
  if (item && file) inbox.toggleKept(item.id, file.path, key);
}

async function discardPart(review: ReviewItem, path: string, hunk: Hunk): Promise<void> {
  if (!(await inbox.discardHunk(review.id, path, hunk))) return;
  if (selectedId === review.id) lineComments = commentsAfterDiscard(lineComments, path, hunk);
  else {
    const draft = lineDrafts.get(review.id);
    if (draft) lineDrafts.set(review.id, commentsAfterDiscard(draft, path, hunk));
  }
  if (inbox.outcome) announcement = outcomeText(inbox.outcome);
}

async function undoDiscardPart(review: ReviewItem): Promise<void> {
  if ((await inbox.undoDiscard(review.id)) && inbox.outcome) announcement = outcomeText(inbox.outcome);
}
/**
 * A worker's item, and a direct one with protected files, is approved only
 * with the current file's diff on screen, read from the same version of its
 * files as the list (`fingerprint`).
 */
const diffShown = $derived(
  !item?.fingerprint || (diff !== null && diff.key === diffKey && diff.patch !== null && diff.fingerprint !== null),
);
const unseen = $derived(item ? looks.unseen(item) : []);
const includable = $derived(item ? looks.includable(item) : []);
const includableUnseen = $derived(item ? looks.includableUnseen(item) : []);
const directWaits = $derived(item ? looks.directWaits(item) : false);
const takeUnseen = $derived(item ? looks.takeUnseen(item) : []);
/** What Approve's description points at: why it waits, and the protected paths it would apply. */
/** The project-moved notice stands above Keep only when it matters: files clash, or an update just ran. */
const noticeUp = $derived(item !== null && ((item.behind?.clashes.length ?? 0) > 0 || inbox.updated?.id === item.id));
const approveWhy = $derived(
  [
    commit && !commitMessage.trim() ? "inbox-commit-why" : diffShown ? null : "inbox-diff-why",
    protectedText ? "inbox-protected" : null,
    sharedText ? "inbox-shared" : null,
    gitText ? "inbox-git" : null,
    directWaits ? "inbox-protected-why" : null,
  ]
    .filter(Boolean)
    .join(" ") || undefined,
);

$effect(() => {
  const project = workspace.project?.id ?? null;
  untrack(() => void inbox.show(project));
});

$effect(() =>
  registerCommand({ id: "inbox.toggle", title: "Reviews", keys: REVIEWS_KEYS, keywords: ["inbox"], run: toggle }),
);
$effect(() =>
  registerContextKeys([
    { keys: "Up/Down", title: "Previous or next item or file", where: "Reviews" },
    { keys: "Mod+Enter", title: "Send the comment", where: "Reviews" },
    { keys: "Escape", title: "Leave the comment or the discard step", where: "Reviews" },
  ]),
);

// Closed by its frame (the close button, Escape): the discard step is over.
$effect(() => {
  if (!opened) untrack(() => (confirmingReject = false));
});

// A person's Review press for a session or task opens on its waiting item.
$effect(() => handleOpenFor((wanted) => void showFor(wanted)));

// An agent asked to show a review (`open_in_ui`): choose it and say so on the
// button, but never open the view or move focus on an agent's behalf. While
// the person reviews, the choice stays theirs: an agent switching the item
// under a focused Approve could get the wrong work approved.
$effect(() =>
  transport.onEvent((event) => {
    if (event.type !== "orchestration.show" || event.data.target.kind !== "review") return;
    if (event.data.project !== workspace.project?.id) return;
    const id = event.data.target.id;
    void inbox.reload().then(() => {
      if (!opened) {
        select(id);
        askedFor.push(id);
        inbox.asked = true;
      } else if (id !== selectedId) {
        const wanted = inbox.items.find((i) => i.id === id);
        if (wanted) announcement = `An agent asks you to look at ${sessionLabel(wanted)}. It is in the list.`;
      }
    });
  }),
);

// Keep a valid item and file selected as the list changes.
$effect(() => {
  const items = inbox.items;
  untrack(() => {
    if (!items.some((i) => i.id === selectedId)) select((inbox.waiting[0] ?? inbox.open[0] ?? items[0])?.id ?? null);
    else if (item && !item.files.some((f) => f.path === selectedPath)) selectedPath = firstFile(item);
  });
});

// The last step lists fewer files: keep one of them chosen.
$effect(() => {
  const files = stepView ? listed : undefined;
  if (!files?.length) return;
  untrack(() => {
    if (!files.some((f) => f.path === selectedPath)) selectedPath = byRisk(files)[0]?.path ?? null;
  });
});

// Load the chosen file's diff, again after each change; the old text stays up while it reloads.
$effect(() => {
  const key = diffKey;
  if (!key) {
    diff = null;
    return;
  }
  const [id = "", path = "", scope = ""] = key.split("\n");
  let live = true;
  untrack(() => {
    if (!diff?.key.startsWith(`${id}\n${path}\n${scope}\n`))
      diff = { key, patch: null, fingerprint: null, error: null };
  });
  inbox.diff(id, path, scope === "step").then(
    (loaded) => {
      if (live) diff = { key, ...loaded, error: null };
    },
    (err: unknown) => {
      if (live) diff = { key, patch: null, fingerprint: null, error: errorText(err) };
    },
  );
  return () => {
    live = false;
  };
});

// A tick covers the version it was given for: once the files change, or one
// needs a new look, it is gone and the person ticks again.
$effect(() => {
  looks.dropStaleTick(item);
});

// A protected file counts as seen once its diff, read from the version of
// the files the list shows, is on screen: never while the view is closed,
// where the chosen file's diff still loads.
$effect(() => {
  // Only the whole diff counts: the last step may leave out what an earlier one did.
  if (!opened || !item || !file?.protected || stepView || !diff || diff.key !== diffKey || diff.patch === null) return;
  const [at, shown, fingerprint] = [item, file, diff.fingerprint];
  untrack(() => looks.saw(at, shown, fingerprint));
});

function select(id: ReviewId | null): void {
  if (id === selectedId) return;
  if (selectedId !== null) {
    drafts.set(selectedId, comment);
    lineDrafts.set(selectedId, lineComments);
  }
  selectedId = id;
  staleDiff = false;
  const next = inbox.items.find((i) => i.id === id);
  // The riskiest file first: its diff is what the person sees.
  selectedPath = next ? firstFile(next) : null;
  looks.untick();
  commit = false;
  commitMessage = next ? defaultCommitMessage(next) : "";
  confirmingReject = false;
  prFor = null;
  asking = false;
  moreOpen = false;
  comment = (id !== null && drafts.get(id)) || "";
  lineComments = (id !== null && lineDrafts.get(id)) || [];
}

/** Opens the inbox; `keep` keeps the item chosen for it. */
async function show(keep = false): Promise<void> {
  mainView.show("reviews");
  // Unless a Review press chose the item: the newest that waits, of those agents asked to show if any.
  const newest = inbox.asked ? inbox.waiting.find((i) => askedFor.includes(i.id)) : inbox.waiting[0];
  if (newest && !keep) select(newest.id);
  inbox.asked = false;
  askedFor = [];

  // Seen means seen in this sitting, not some earlier one.
  looks.forget();
  // Never show a list older than the moment the person looks at it.
  void inbox.reload();
  await tick();
  const target =
    dialog?.querySelector<HTMLElement>("[data-item][aria-current='true']") ??
    dialog?.querySelector<HTMLElement>("[data-item]") ??
    dialog?.querySelector<HTMLElement>("h2");
  target?.focus();
}

/** Opens on the waiting item of the first of `wanted` that has one. */
async function showFor(wanted: SessionId[]): Promise<void> {
  await inbox.reload();
  const found = wanted.map((s) => inbox.waiting.find((i) => i.session === s)).find((i) => i !== undefined);
  if (found) select(found.id);
  if (!opened) await show(true);
}

/** Opens the comment box and puts the cursor in it. */
async function askForChanges(): Promise<void> {
  asking = true;
  await tick();
  const field = document.getElementById("inbox-comment");
  field?.focus();
  // The whole box, its Send button too, above the bar that stays in view.
  field?.closest("form")?.scrollIntoView?.({ block: "nearest" });
}

/** What Keep does, as its tooltip: the bar stays one row of buttons. */
function keepTip(review: ReviewItem): string {
  const detail = approveDetail(review);
  return detail ? `${approveHint(review)} ${detail}` : approveHint(review);
}

/** The dialog closed: say what it sent, and give focus back to the item. */
async function closePr(said?: string): Promise<void> {
  prFor = null;
  if (said) announcement = said;
  await tick();
  const target =
    dialog?.querySelector<HTMLElement>("[data-open-pr]") ??
    dialog?.querySelector<HTMLElement>("[data-testid=pr-chip]") ??
    dialog?.querySelector<HTMLElement>("#inbox-item-title");
  target?.focus();
}

function close(): void {
  confirmingReject = false;
  prFor = null;
  mainView.close();
}

function toggle(): void {
  if (opened) close();
  else void show();
}

function sessionLabel(review: ReviewItem): string {
  return itemTitle(review, sessions.name(review.session));
}

/** The file to show first: the riskiest the agent changed, else any. */
function firstFile(review: ReviewItem): string | null {
  const others = new Set(othersOf(review).map((f) => f.path));
  const own = review.files.filter((f) => !others.has(f.path));
  return byRisk(own.length > 0 ? own : review.files)[0]?.path ?? null;
}

/** Arrow keys move focus (and the choice) within a list of buttons. */
function moveIn(event: KeyboardEvent, selector: string, pick: (el: HTMLElement) => void): void {
  // Left and right too: a narrow view lays the items out in a row.
  const step = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[event.code];
  if (step === undefined && event.code !== "Home" && event.code !== "End") return;
  const all = [...(dialog?.querySelectorAll<HTMLElement>(selector) ?? [])];
  const at = all.indexOf(event.target as HTMLElement);
  if (at < 0) return;
  event.preventDefault();
  const next =
    event.code === "Home"
      ? 0
      : event.code === "End"
        ? all.length - 1
        : Math.max(0, Math.min(all.length - 1, at + (step ?? 0)));
  const target = all[next];
  if (!target) return;
  pick(target);
  target.focus();
}

async function cancelReject(): Promise<void> {
  confirmingReject = false;
  await tick();
  dialog?.querySelector<HTMLElement>("[data-start-reject]")?.focus();
}

/** Escape in the discard step leaves the step; the next one closes the view. */
function onViewKeydown(event: KeyboardEvent): void {
  if (event.code !== "Escape" || event.defaultPrevented || !confirmingReject) return;
  event.preventDefault();
  void cancelReject();
}

/**
 * After an action the pressed button is gone: focus the undo button when there
 * is one, else the item's heading, so keyboard users stay on this item.
 */
async function refocus(): Promise<void> {
  await tick();
  const target =
    dialog?.querySelector<HTMLElement>("[data-testid=inbox-undo-reject]") ??
    dialog?.querySelector<HTMLElement>("#inbox-item-title");
  target?.focus();
}

async function approve(review: ReviewItem): Promise<void> {
  const message = commit ? commitMessage.trim() : null;
  if (commit && !message) return;
  // The diff on screen must be of the files approve would land: if it was
  // read from another version of the worker's files, show both anew first.
  if (review.fingerprint && !diffShown) return;
  if (directWaits) return;
  const shown = diff?.fingerprint ?? null;
  if (review.fingerprint && shown !== review.fingerprint) {
    staleDiff = true;
    await inbox.recheck();
    return;
  }
  staleDiff = false;
  // A direct item's protected files are kept once each was seen; a worker's
  // are copied only if the person ticked the box after seeing each.
  if ((await inbox.approve(review.id, message, looks.included(review))) && inbox.outcome) {
    // The person picked another item while the keep ran: their pick wins.
    if (selectedId !== review.id) {
      announcement = `Kept ${shortTitle(review, sessions.name(review.session))}.`;
      return;
    }
    // The note on what was not copied is not read out by itself.
    const now = inbox.items.find((i) => i.id === review.id);
    const left = now?.state === "partly_approved" ? ` ${notCopiedHint(now, keptFrom)}` : "";
    const next = now?.state === "approved" && inbox.outcome.conflicts.length === 0 ? nextWaiting(review.id) : null;
    if (!next) {
      announcement = `${outcomeText(inbox.outcome)}${left}`;
      await refocus();
      return;
    }
    // Done with this one: on to the next that waits, as approvals move to the next card.
    announcement = `Kept ${shortTitle(review, sessions.name(review.session))}.${outcomeText(inbox.outcome).slice("Kept.".length)}`;
    select(next.id);
    await tick();
    dialog?.querySelector<HTMLElement>(`[data-item="${next.id}"]`)?.focus();
  }
}

/** The open items of the shown item's task across repositories (`docs/specs/multi-repo.md`). */
const parts = $derived(item ? taskParts(item, inbox.items) : []);
const partsWait = $derived(parts.length > 1 ? keepAllWaits(parts, repoName) : null);
let keepingAll = $state(false);

/**
 * Keeps every open part of a task across repositories, main first, each as
 * its own Keep without a commit: with the fingerprint listed here, its own
 * check and its own refusals. Stops at the first part that is refused or
 * leaves conflicts, which stays selected.
 */
async function keepAll(): Promise<void> {
  if (keepingAll || partsWait || parts.length < 2) return;
  keepingAll = true;
  try {
    const todo = [...parts];
    for (const part of todo) {
      const kept = await inbox.approve(part.id, null);
      const now = inbox.items.find((i) => i.id === part.id);
      if (!kept || now?.state !== "approved" || (inbox.outcome?.conflicts.length ?? 0) > 0) {
        select(part.id);
        announcement = `Kept all up to ${repoName(part.project)}, which needs a look.${inbox.outcome ? ` ${outcomeText(inbox.outcome)}` : ""}`;
        await refocus();
        return;
      }
    }
    announcement = `Kept all ${todo.length} repositories.`;
    await refocus();
  } finally {
    keepingAll = false;
  }
}

/** The waiting item after `id` in the list as shown, else the first one before it. */
function nextWaiting(id: ReviewId): ReviewItem | null {
  const shown = groups.flatMap((g) => g.items);
  const at = shown.findIndex((i) => i.id === id);
  const waits = (i: ReviewItem) => i.id !== id && inbox.waiting.includes(i);
  return shown.slice(at + 1).find(waits) ?? shown.slice(0, at).find(waits) ?? null;
}

async function reject(review: ReviewItem): Promise<void> {
  if (await inbox.reject(review.id)) {
    confirmingReject = false;
    if (inbox.outcome) announcement = outcomeText(inbox.outcome);
    // Focus stays where the person went if they picked another item meanwhile.
    if (selectedId === review.id) await refocus();
  }
}

async function undoReject(review: ReviewItem): Promise<void> {
  if ((await inbox.undoReject(review.id)) && inbox.outcome) {
    announcement = outcomeText(inbox.outcome);
    await refocus();
  }
}

async function undoKeep(review: ReviewItem): Promise<void> {
  if ((await inbox.undoKeep(review.id)) && inbox.outcome) {
    select(review.id);
    announcement = outcomeText(inbox.outcome);
    await refocus();
  }
}

async function take(review: ReviewItem): Promise<void> {
  if (looks.takeUnseen(review).length > 0) return;
  // Each protected file left was seen: replacing copies them too.
  if ((await inbox.take(review.id, looks.takeGuarded(review).length > 0)) && inbox.outcome) {
    announcement = outcomeText(inbox.outcome);
    await refocus();
  }
}

async function undoTake(review: ReviewItem): Promise<void> {
  if ((await inbox.undoTake(review.id)) && inbox.outcome) {
    announcement = outcomeText(inbox.outcome);
    await refocus();
  }
}

async function resolve(review: ReviewItem): Promise<void> {
  if ((await inbox.resolve(review.id)) && inbox.outcome) {
    announcement = outcomeText(inbox.outcome);
    await refocus();
  }
}

async function sendComment(review: ReviewItem): Promise<void> {
  const text = comment.trim();
  if (!text && lineComments.length === 0) return;
  if (await inbox.comment(review.id, text, lineComments)) {
    comment = "";
    lineComments = [];
    asking = false;
    announcement = "Comment sent. This review updates when the changes do.";
    const project = workspace.project?.id;
    if (remember && text && project) {
      remember = false;
      try {
        await rememberRule(transport, project, text);
        announcement = `Comment sent and added to ${RULES_FILE}, so later tasks follow it too.`;
      } catch (err) {
        announcement = `Comment sent. Could not add it to ${RULES_FILE}: ${errorText(err)}`;
      }
    }
  }
}

/** Says what actually happened: a reject that restored nothing says so and why. */
function outcomeText(outcome: Outcome): string {
  const of = inbox.items.find((i) => i.id === outcome.id);
  const worker = of?.mode === "isolated";
  const files = outcome.conflicts.join(", ");
  const left =
    outcome.conflicts.length === 0
      ? ""
      : worker && outcome.action === "approved"
        ? // Which and why is said once, in the note below.
          ` ${outcome.conflicts.length === 1 ? "One file was" : "Some files were"} not copied: see why below.`
        : ` Kept as you changed them: ${files}.`;
  if (outcome.action === "resolved") return "Marked done. The files stay as they are now.";
  if (outcome.action === "discarded_part")
    return `Discarded that part of ${outcome.restored.join(", ")}. The rest waits for you to keep or discard it.`;
  if (outcome.action === "undone_part") return `Put back the discarded part of ${outcome.restored.join(", ")}.`;
  if (outcome.action === "taken") {
    const put = outcome.restored.length > 0 ? `Replaced with the copy's version: ${outcome.restored.join(", ")}.` : "";
    const kept =
      outcome.conflicts.length > 0
        ? ` Not replaced, because the agent changed them after you kept its changes: ${outcome.conflicts.join(", ")}.`
        : "";
    return `${put}${kept}`.trim() || "Nothing was replaced.";
  }
  if (outcome.action === "untaken") {
    const back = outcome.restored.length > 0 ? `Your versions are back: ${outcome.restored.join(", ")}.` : "";
    const left =
      outcome.conflicts.length > 0
        ? ` Not put back, because you changed them after the replace: ${outcome.conflicts.join(", ")}.`
        : "";
    return `${back}${left}`.trim() || "Nothing needed putting back.";
  }
  if (outcome.action === "approved") {
    const what = "Kept.";
    const committed = outcome.commit ? ` Committed as “${outcome.commit}”.` : "";
    return `${what}${committed}${left}`;
  }
  if (outcome.action === "unkept") {
    const back = outcome.restored.length > 0 ? ` Your versions are back: ${outcome.restored.join(", ")}.` : "";
    const stayed =
      outcome.conflicts.length > 0
        ? ` Not put back, because you changed them after the keep: ${outcome.conflicts.join(", ")}.`
        : "";
    const after =
      of?.state === "rejected"
        ? " The separate copy was already removed, so these changes now count as discarded."
        : " The changes wait for you again.";
    return `Keep undone.${back}${stayed}${after}`;
  }
  if (outcome.action === "undone") {
    const back =
      outcome.restored.length === 0 ? " Nothing needed putting back." : ` Put back: ${outcome.restored.join(", ")}.`;
    return `Discard undone.${back}${left}`;
  }
  if (outcome.restored.length === 0) {
    return `Discarded, but nothing was restored: no file here was changed only by the agent's file tools, so all of them stay as they are.${left}`;
  }
  if (worker) return `Discarded. Removed from the separate copy: ${outcome.restored.join(", ")}.${left}`;
  return `Discarded. Restored: ${outcome.restored.join(", ")}.${left}`;
}

function onCommentKeydown(event: KeyboardEvent, review: ReviewItem): void {
  if (event.code === "Enter" && (event.ctrlKey || event.metaKey)) {
    event.preventDefault();
    void sendComment(review);
  } else if (event.code === "Escape" && comment) {
    // The first Escape leaves the field for the item's heading and keeps
    // the draft; the next one closes the view.
    event.preventDefault();
    dialog?.querySelector<HTMLElement>("#inbox-item-title")?.focus();
  }
}
</script>

{#snippet fileEntry(item: ReviewItem, changed: FileChange)}
  {@const markers = fileMarkers(
    changed,
    shared.has(changed.path),
    item.not_copied.includes(changed.path) ? item.state : null,
    keptFrom.get(changed.path) ?? null,
    keptBefore.get(changed.path) ?? null,
  )}
  <li>
    <button
      type="button"
      class="entry"
      data-file={changed.path}
      aria-current={changed.path === selectedPath}
      tabindex={changed.path === selectedPath ? 0 : -1}
      onclick={() => (selectedPath = changed.path)}
      onkeydown={(e) =>
        moveIn(e, "[data-file]", (el) => (selectedPath = el.dataset.file ?? null))}
    >
      <span class="name">{changed.path}</span>
      <span class="meta">{fileSummary(changed)}</span>
      {#each markers as marker}
        <span
          class="marker"
          class:protected={marker === PROTECTED_MARKER}
          data-testid="file-marker">{marker}</span
        >
      {/each}
      {#if changed.protected}
        <span class="meta" data-testid="file-reason">{protectedReason(changed)}</span>
      {:else if riskReason(changed)}
        <span class="meta" data-testid="file-risk">{riskReason(changed)}</span>
      {/if}
    </button>
  </li>
{/snippet}

{#if opened}
  <ViewFrame name="reviews" testid="inbox">
    {#snippet tools()}<span class="project">{workspace.project?.name ?? "No project"}</span>{/snippet}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="inbox" bind:this={dialog} onkeydown={onViewKeydown}>
      {#if inbox.error}
        <p class="error" role="alert">{inbox.error}</p>
      {/if}
      {#if staleDiff}
        <p class="error" role="alert" data-testid="inbox-stale">
          The copy's files changed since this diff loaded, so nothing was kept. Look at them again, then keep the changes.
        </p>
      {/if}
      <p class="visually-hidden" role="status">{announcement}</p>
      {#if lastKept}
        <p class="kept-line" data-testid="inbox-kept-line">
          Kept {shortTitle(lastKept, sessions.name(lastKept.session))}.
          <button type="button" class="btn quiet sm" onclick={() => lastKept && void undoKeep(lastKept)}>Undo keep</button>
        </p>
      {/if}

      {#if !workspace.project}
        <p class="empty">Open a project to review changes.</p>
      {:else if inbox.items.length === 0}
        {#if inbox.loading}
          <p class="empty">Loading reviews…</p>
        {:else}
          <EmptyState
            centred
            headline="Nothing to review"
            line="Changes from your tasks wait here."
          />
        {/if}
      {:else}
        <div class="body">
          <nav aria-label="Review items">
            <ul>
              {#each groups as group (group.items[0]?.id)}
                {#if group.task}<li class="group" title={group.task}>{group.task}</li>{/if}
                {#each group.items as review (review.id)}
                <li>
                  <button
                    type="button"
                    class="entry"
                    class:flagged={protectedTag(review) !== null || gitTag(review) !== null}
                    data-item={review.id}
                    title={sessionLabel(review)}
                    aria-current={review.id === selectedId}
                    tabindex={review.id === selectedId ? 0 : -1}
                    onclick={() => select(review.id)}
                    onkeydown={(e) =>
                      moveIn(e, "[data-item]", (el) => select(el.dataset.item ?? null))}
                  >
                    <span class="name"
                      >{shortTitle(review, sessions.name(review.session))}{#if repoTag(review, repoName)}<span
                          class="repo"
                          data-testid="item-repo"> · {repoTag(review, repoName)}</span
                        >{/if}</span
                    >
                    <!-- "Waiting for review" is what every new item is, so only other states are named. -->
                    <span class="meta"
                      >{#if review.state !== "open"}<span class="state {review.state}">{STATE_LABEL[review.state]}</span
                        ><span class="count"> · </span>{/if}<span class="count">{itemSummary(review)}</span></span
                    >
                    {#if protectedTag(review)}
                      <span class="marker protected" data-testid="item-protected">{protectedTag(review)}</span>
                    {/if}
                    {#if gitTag(review)}
                      <span class="marker protected" data-testid="item-git">{gitTag(review)}</span>
                    {/if}
                  </button>
                </li>
                {/each}
              {/each}
            </ul>
          </nav>

          {#if item}
            <section class="detail" aria-labelledby="inbox-item-title" data-testid="inbox-item">
              <div class="decide">
              <div class="item-head">
                <h3 id="inbox-item-title" tabindex="-1">{shortTitle(item, sessions.name(item.session))}</h3>
                {#if item.state !== "open"}<span class="state {item.state}">{STATE_LABEL[item.state]}</span>{/if}
                {#if brief}
                  <TaskSummary summary={brief} />
                {:else if item.summary}
                  <p class="summary" title="The agent's summary">{item.summary}</p>
                {/if}
                {#if item.check}
                  <p class="check-line" data-state={item.check.state} data-testid="inbox-check">
                    <span title={item.check.command}>{checkText(item.check)}</span>
                    <button
                      type="button"
                      class="btn quiet sm"
                      aria-expanded={logOpen}
                      aria-controls="inbox-check-log"
                      onclick={() => {
                        checkLog = null;
                        logFor = logOpen ? null : item.id;
                      }}>{logOpen ? "Hide log" : "Show log"}</button
                    >
                    {#if canRunAgain(item.check) && (item.state === "open" || item.state === "published")}
                      <button type="button" class="btn quiet sm" onclick={() => inbox.runCheck(item.id)}>Run again</button>
                    {/if}
                  </p>
                  {#if logOpen}
                    <pre class="check-log" id="inbox-check-log" data-testid="inbox-check-log">{checkLog ??
                        "Loading…"}</pre>
                  {/if}
                {/if}
                <LookCloser {inbox} {item} onopen={(path) => (selectedPath = path)} />
                <AgentShots {inbox} {item} />
                {#if gitText}
                  <p class="protected" id="inbox-git" role="note" data-testid="inbox-git">{gitText}</p>
                {/if}
                {#if repoLine(item, repoName)}
                  <p class="attempts" data-testid="inbox-repos">
                    {repoLine(item, repoName)}
                    {#if parts.length > 1}
                      <button
                        type="button"
                        class="btn sm"
                        data-testid="inbox-keep-all"
                        aria-disabled={keepingAll || partsWait !== null}
                        aria-describedby={partsWait ? "inbox-keep-all-why" : undefined}
                        onclick={() => void keepAll()}>Keep all {parts.length} repositories</button
                      >
                    {/if}
                  </p>
                  {#if partsWait}
                    <p class="hint" id="inbox-keep-all-why" data-testid="inbox-keep-all-why">{partsWait}</p>
                  {/if}
                {/if}
                {#if attempts}
                  <p class="attempts" data-testid="inbox-attempts">
                    {#if attempts.kept === null}
                      One of {attempts.total} attempts at this task. Compare them, keep the best, then discard the rest
                      here.
                    {:else if attempts.rest.length > 0}
                      {attempts.kept === item.session ? "You kept this attempt." : `You kept ${shortTitle(item, sessions.name(attempts.kept))}.`}
                      <button
                        type="button"
                        class="btn danger sm"
                        disabled={discarding}
                        data-testid="inbox-discard-attempts"
                        onclick={() => attempts && void discardRest(attempts.rest)}
                        >{attempts.rest.length === 1
                          ? "Discard the other attempt"
                          : `Discard the other ${attempts.rest.length} attempts`}</button
                      >
                    {/if}
                  </p>
                {/if}
                <!-- A plain "Kept." would only repeat the state beside the title. -->
                {#if outcome && outcomeText(outcome) !== "Kept."}
                  <p class="outcome" data-testid="inbox-outcome">
                    {outcomeText(outcome)}
                  </p>
                {/if}
              </div>

              {#if item.pull_request}
                <PrPanel {inbox} {item} pr={item.pull_request} onsaid={(said) => (announcement = said)} />
              {/if}

              {#if item.state === "partly_approved"}
                <div class="actions" role="group" aria-label="Files that were not copied">
                  <p class="hint" data-testid="inbox-not-copied">{notCopiedHint(item, keptFrom)}</p>
                  {#if takeUnseen.length > 0}
                    <p class="hint" id="inbox-take-why" data-testid="inbox-take-why">
                      Replacing waits until you have looked at the diff of each file that can run code or change agent
                      rules: {takeUnseen.map(fileName).join(", ")}.
                    </p>
                  {/if}
                  <div class="buttons">
                    <button
                      class="btn sm"
                      type="button"
                      data-testid="inbox-take"
                      aria-disabled={busy || takeUnseen.length > 0}
                      aria-describedby={takeUnseen.length > 0 ? "inbox-take-why" : undefined}
                      onclick={() => {
                        if (!busy) void take(item);
                      }}>Replace mine with the copy's version</button
                    >
                    <button
                      class="btn sm"
                      type="button"
                      data-testid="inbox-resolve"
                      aria-disabled={busy}
                      onclick={() => {
                        if (!busy) void resolve(item);
                      }}>Mark done</button
                    >
                  </div>
                </div>
              {/if}

              {#if (item.state === "approved" || item.state === "partly_approved") && !item.can_undo_take}
                <div class="after-keep">
                  <AfterKeep
                    {inbox}
                    {item}
                    task={taskOf(item, sessions.name(item.session)) ?? sessions.name(item.session)}
                    onundo={() => void undoKeep(item)}
                    onpr={() => (prFor = item.id)}
                  />
                </div>
                {#if prFor === item.id}
                  <PrDialog {inbox} {item} onclose={(said) => void closePr(said)} />
                {/if}
              {/if}

              {#if item.can_undo_take}
                <div class="actions" role="group" aria-label="Undo the copy">
                  <p class="hint">Puts back your versions from just before you replaced them.</p>
                  <div class="buttons">
                    <button
                      class="btn sm"
                      type="button"
                      data-testid="inbox-undo-take"
                      aria-disabled={busy}
                      onclick={() => {
                        if (!busy) void undoTake(item);
                      }}>Undo replace</button
                    >
                    {#if item.state === "approved"}
                      <button
                        class="btn sm"
                        type="button"
                        data-testid="inbox-keep-take"
                        aria-disabled={busy}
                        onclick={() => {
                          if (!busy) void resolve(item);
                        }}>Keep the copy's version</button
                      >
                    {/if}
                  </div>
                </div>
              {/if}

              {#if item.state === "rejected" && item.can_undo}
                <div class="actions" role="group" aria-label="Undo the discard">
                  <p class="hint">Puts back the files the discard restored. Files changed since stay as they are.</p>
                  <div class="buttons">
                    <button
                      class="btn sm"
                      type="button"
                      data-testid="inbox-undo-reject"
                      aria-disabled={busy}
                      onclick={() => {
                        if (!busy) void undoReject(item);
                      }}>Undo discard</button
                    >
                  </div>
                </div>
              {/if}

                <ExplainCard
                  {explainer}
                  {item}
                  task={taskOf(item, sessions.name(item.session)) ?? sessions.name(item.session)}
                  onselect={(path) => (selectedPath = path)}
                />
                <SecondOpinion
                  reading={opinions}
                  {item}
                  task={taskOf(item, sessions.name(item.session)) ?? sessions.name(item.session)}
                  author={sessions.byId.get(item.session)?.agent ?? null}
                  startable={names.startable}
                  onselect={(path) => (selectedPath = path)}
                  onask={(text) => {
                    comment = text;
                    void tick().then(() => document.getElementById("inbox-comment")?.focus());
                  }}
                />
                {#if item.last_step}
                  <div class="scope-row"><StepScope {inbox} /></div>
                {/if}
                {#if stepView && listed?.length === 0}
                  <p class="hint" data-testid="inbox-step-empty">The last step changed no files.</p>
                {/if}
                <!-- A kept item says it once, after the keep. -->
                {#if item.mode !== "isolated" && ordered.length === 0 && otherFiles.length > 0 && item.state !== "approved" && item.state !== "partly_approved"}
                  <p class="hint" data-testid="inbox-no-agent-files">The agent's tools changed none of these files.</p>
                {/if}
                {#if ordered.length > 0}
                <ul class="files" aria-label="Changed files, those to look at most carefully first">
                  {#each ordered as changed (changed.path)}
                    {@render fileEntry(item, changed)}
                  {/each}
                </ul>
                {/if}
                {#if otherFiles.length > 0}
                  <!-- Open when nothing else is listed: these may still be the agent's (a program it left running). -->
                  <details class="others" data-testid="inbox-others" open={ordered.length === 0}>
                    <summary>{othersLabel}</summary>
                    <p class="hint">
                      By you, another app or a program the agent left running. Keep and Discard leave them as they are.
                    </p>
                    <ul class="files" aria-label="Files changed by others">
                      {#each otherFiles as changed (changed.path)}
                        {@render fileEntry(item, changed)}
                      {/each}
                    </ul>
                  </details>
                {/if}
              {#if item.state !== "approved"}
                {#if asking || comment.trim() || lineComments.length > 0}
                  <form
                    class="comment"
                    onsubmit={(e) => {
                      e.preventDefault();
                      void sendComment(item);
                    }}
                  >
                    <label for="inbox-comment">Comment</label>
                    {#if lineComments.length > 0}
                      <p class="hint" data-testid="inbox-line-comments">
                        {lineComments.length === 1 ? "1 comment on a line goes" : `${lineComments.length} comments on lines go`}
                        with it.
                        <button class="btn danger sm" type="button" onclick={() => (lineComments = [])}>Remove them</button>
                      </p>
                    {/if}
                    <textarea
                      id="inbox-comment"
                      rows="2"
                      bind:value={comment}
                      aria-keyshortcuts="Control+Enter Meta+Enter"
                      onkeydown={(e) => onCommentKeydown(e, item)}
                    ></textarea>
                    <label class="remember" title={`Adds the comment to ${RULES_FILE}, which every agent reads first`}>
                      <input type="checkbox" bind:checked={remember} data-testid="inbox-remember" />
                      Remember this for later tasks
                    </label>
                    <button class="btn primary sm" type="submit" aria-disabled={busy || (!comment.trim() && lineComments.length === 0)}
                      >Send comment ({modEnter})</button
                    >
                  </form>
                {:else if item.state !== "open" && item.state !== "published"}
                  <p class="comment">
                    <button type="button" class="btn quiet sm" onclick={askForChanges}>Ask for changes</button>
                  </p>
                {/if}
              {/if}

              {#if item.state === "open" || item.state === "published"}
                <!-- One bar: Keep, Discard, Ask for changes; the rest only when needed or under More. -->
                <div class="actions" role="group" aria-label="Decide on this review">
                  {#if noticeUp}
                    <BehindNotice
                      {inbox}
                      {item}
                      onsaid={(said) => (announcement = said)}
                      onask={(text) => {
                        comment = text;
                        void tick().then(() => document.getElementById("inbox-comment")?.focus());
                      }}
                    />
                  {/if}
                  {#if protectedText}
                    <p class="protected" id="inbox-protected" data-testid="inbox-protected">{protectedText}</p>
                  {/if}
                  {#if sharedText}
                    <p class="hint" id="inbox-shared" data-testid="inbox-shared">{sharedText}</p>
                  {/if}
                  {#if directWaits}
                    <p class="hint" id="inbox-protected-why" data-testid="inbox-protected-why">
                      Keep changes waits until you have looked at the diff of each of these: {unseen
                        .map(fileName)
                        .join(", ")}. Select each one in the list of changed files.
                    </p>
                  {/if}
                  {#if includable.length > 0}
                    <label class="check">
                      <input
                        type="checkbox"
                        data-testid="inbox-include-protected"
                        checked={looks.ticked(item)}
                        onclick={(e) => {
                          // Stays focusable so its explanation is read out, but cannot be ticked yet.
                          if (includableUnseen.length > 0) e.preventDefault();
                        }}
                        onchange={(e) => looks.tick(item, e.currentTarget.checked)}
                        aria-disabled={includableUnseen.length > 0}
                        aria-describedby={includableUnseen.length > 0 ? "inbox-include-why" : undefined}
                      />
                      Also apply protected files: {includable.map(fileName).join(", ")}
                    </label>
                    {#if includableUnseen.length > 0}
                      <p class="hint" id="inbox-include-why" data-testid="inbox-include-why">
                        To include them, look at the diff of each first: {includableUnseen.map(fileName).join(", ")}.
                      </p>
                    {/if}
                  {/if}
                  {#if moreOpen}
                    <div class="more" id="inbox-more" data-testid="inbox-more">
                      <label class="check">
                        <input type="checkbox" bind:checked={commit} />
                        Commit the agent's files
                      </label>
                      {#if canOpenPr(item) && !confirmingReject}
                        <!-- Another way to land the work, quieter than Keep and Discard. -->
                        <button
                          type="button"
                          class="btn quiet sm"
                          data-open-pr
                          aria-disabled={busy}
                          onclick={() => {
                            if (!busy) prFor = item.id;
                          }}>Open pull request…</button
                        >
                      {/if}
                      {#if item.behind && !noticeUp}
                        <BehindNotice {inbox} {item} onsaid={(said) => (announcement = said)} onask={() => {}} />
                      {/if}
                    </div>
                  {/if}
                  {#if commit}
                    <label class="field">
                      Commit message
                      <input type="text" bind:value={commitMessage} aria-describedby="inbox-commit-why" />
                    </label>
                    {#if !commitMessage.trim()}
                      <p class="hint" id="inbox-commit-why">Write a commit message to keep and commit.</p>
                    {/if}
                  {/if}
                  {#if !diffShown}
                    <p class="hint" id="inbox-diff-why" data-testid="inbox-diff-why">
                      {diff?.error
                        ? "The diff of this file did not load, so Keep changes waits: you keep only what you have seen."
                        : "Keep changes waits until the diff of this file has loaded."}
                    </p>
                  {/if}
                  {#if confirmingReject}
                    <div class="confirm" role="group" aria-labelledby="inbox-reject-hint">
                      <p id="inbox-reject-hint">{rejectHint(item)}</p>
                      <div class="buttons">
                        <button
                          type="button"
                          class="btn danger reject"
                          data-confirm-reject
                          aria-disabled={busy}
                          onclick={() => {
                            if (!busy) void reject(item);
                          }}>Discard the changes</button
                        >
                        <button class="btn quiet" type="button" data-cancel-reject onclick={cancelReject}>Cancel</button>
                      </div>
                    </div>
                  {:else}
                    <div class="buttons bar">
                      <button
                        type="button"
                        class="btn primary sm approve"
                        title={keepTip(item)}
                        aria-disabled={busy || (commit && !commitMessage.trim()) || !diffShown || directWaits}
                        aria-describedby={approveWhy}
                        onclick={() => {
                          if (!busy) void approve(item);
                        }}>{commit ? "Keep and commit" : "Keep changes"}</button
                      >
                      <button
                        class="btn danger sm"
                        type="button"
                        data-start-reject
                        aria-disabled={busy}
                        onclick={async () => {
                          confirmingReject = true;
                          await tick();
                          // Start on the safe choice, so a second Enter does not reject.
                          dialog?.querySelector<HTMLElement>("[data-cancel-reject]")?.focus();
                        }}>Discard…</button
                      >
                      <span class="end">
                      {#if !asking && !comment.trim() && lineComments.length === 0}
                        <button type="button" class="btn sm" onclick={askForChanges}>Ask for changes</button>
                      {/if}
                      <button
                        type="button"
                        class="btn quiet icon sm icon"
                        aria-label="More choices"
                        title="More choices"
                        aria-expanded={moreOpen}
                        aria-controls={moreOpen ? "inbox-more" : undefined}
                        onclick={() => (moreOpen = !moreOpen)}><Icon name="more" /></button
                      >
                      </span>
                    </div>
                  {/if}
                  {#if prFor === item.id}
                    <PrDialog {inbox} {item} onclose={(said) => void closePr(said)} />
                  {/if}
                </div>
              {/if}
              </div>
                <div class="diff" data-testid="inbox-diff">
                  {#if fileExplained}
                    <p class="explained" data-testid="inbox-file-explained">
                      <Icon name="sparkles" small />{fileExplained}
                    </p>
                  {/if}
                  {#if item.can_undo_discard}
                    <p class="hint undo-part">
                      <button
                        class="btn sm"
                        type="button"
                        data-testid="inbox-undo-part"
                        aria-disabled={busy}
                        onclick={() => {
                          if (!busy) void undoDiscardPart(item);
                        }}>Put back the last discarded part</button
                      >
                    </p>
                  {/if}
                  {#if !file}
                    <p class="empty">
                      {item.git_changes.length > 0
                        ? "No file of the project changed, so there is no diff. Only git's settings changed: see the warning above."
                        : "This review has no files."}
                    </p>
                  {:else if diff?.error}
                    <p class="error" role="alert">Could not load the diff of {file.path}: {diff.error}</p>
                  {:else if diff?.patch === null || !diff}
                    <p class="empty">Loading the diff…</p>
                  {:else if diff.patch === ""}
                    <p class="empty">No textual changes in {file.path}.</p>
                  {:else if item.state === "open" || item.state === "published"}
                    <HunkDiff
                      patch={diff.patch}
                      path={file.path}
                      discard={stepView ? "Parts are discarded from All changes." : discardable}
                      {busy}
                      kept={keptHere}
                      comments={lineComments.filter((c) => c.path === file.path)}
                      onkeep={toggleKept}
                      ondiscard={(hunk) => void discardPart(item, file.path, hunk)}
                      oncomment={(c) => (lineComments = [...lineComments, c])}
                      onuncomment={(c) => (lineComments = lineComments.filter((x) => x !== c))}
                      stepOf={(part) => stepOf(part, steps)}
                    />
                  {:else}
                    <PatchView text={diff.patch} />
                  {/if}
                </div>
            </section>
          {/if}
        </div>
      {/if}
    </div>
  </ViewFrame>
{/if}

<style>
  input[aria-disabled="true"] {
    opacity: 0.55;
    cursor: default;
  }

  /* Wide enough: the list, the decision with the files, and the diff beside them. */
  .inbox {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    container-type: inline-size;
  }
  h3 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }
  .project,
  .meta,
  .hint,
  .empty,
  .summary,
  .check-line,
  .field {
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
  .empty {
    padding: var(--sp-3) var(--sp-5);
    margin: 0;
  }
  /* Quiet: a word and the log behind a click; only a failure takes the danger colour. */
  .check-line {
    display: flex;
    align-items: baseline;
    gap: var(--sp-2);
    margin: var(--sp-1) 0 0;
  }
  .check-line[data-state="failed"] > span {
    color: var(--danger);
  }
  .check-log {
    max-height: 240px;
    overflow: auto;
    margin: var(--sp-1) 0 0;
    padding: var(--sp-2);
    border-radius: var(--radius-sm);
    background: var(--s2);
    color: var(--text);
    font: 12px/1.4 var(--mono);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .error {
    color: var(--danger);
    margin: var(--sp-1) var(--sp-5);
  }
  .kept-line {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    margin: var(--sp-1) var(--sp-5);
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
  .body {
    flex: 1;
    display: grid;
    grid-template-columns: 220px minmax(0, 1fr);
    min-height: 0;
  }
  nav {
    overflow: auto;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: var(--sp-1) var(--sp-2);
  }
  .entry {
    all: unset;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: 2px;
    width: 100%;
    padding: var(--sp-2) var(--sp-3);
    border-radius: var(--radius);
    cursor: pointer;
    overflow-wrap: anywhere;
  }
  .entry:hover,
  .entry[aria-current="true"] {
    background: var(--s3);
  }
  .entry[aria-current="true"] .name {
    font-weight: 500;
  }
  .entry:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  /* Items with protected files or git changes stand out in the list. */
  /* One line each: the full title is the entry's tooltip. */
  .entry .name,
  .entry .meta,
  .group {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .group {
    padding: var(--sp-3) var(--sp-3) 2px;
    font-size: var(--fs-ui);
    font-weight: 600;
    color: var(--text-2);
  }
  .more {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding: var(--sp-3) var(--sp-3);
    background: var(--s3);
    border-radius: var(--radius);
  }
  .entry.flagged .name::before {

    content: "";
    display: inline-block;
    width: 7px;
    height: 7px;
    margin-right: var(--sp-2);
    border-radius: 50%;
    background: var(--danger);
    vertical-align: middle;
  }
  .state {
    font-size: var(--fs-ui);
    font-weight: 500;
  }
  .state.open,
  .state.partly_approved {
    color: var(--warn);
  }
  .state.approved,
  .state.published {
    color: var(--ok);
  }
  .quiet {
    align-self: flex-start;
    color: var(--text-2);
    background: transparent;
  }
  .quiet:hover {
    background: var(--s3);
  }
  .state.rejected {
    color: var(--danger);
  }
  .marker {
    align-self: flex-start;
    padding: 1px var(--sp-2);
    font-size: var(--fs-ui-sm);
    font-weight: 500;
    color: var(--warn);
    background: var(--warn-soft);
    border-radius: var(--radius-sm);
  }
  .detail {
    display: grid;
    grid-template-columns: minmax(280px, 360px) minmax(0, 1fr);
    min-width: 0;
    min-height: 0;
  }
  .decide {
    display: flex;
    flex-direction: column;
    min-height: 0;
    overflow: auto;
  }
  /* What scrolls into view stops above the decision bar. */
  .decide,
  .detail {
    scroll-padding-bottom: 72px;
  }
  .item-head,
  .actions,
  .after-keep,
  .comment {
    padding: var(--sp-3) var(--sp-4) 0;
  }
  .item-head {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: var(--sp-1) var(--sp-2);
    padding-top: var(--sp-4);
  }
  .item-head p {
    flex-basis: 100%;
    margin: 0;
  }
  .attempts {
    margin: 0;
    font: var(--t-small);
    color: var(--text-2);
  }
  .outcome {
    color: var(--text);
  }
  /* The decision sits at the bottom of the column and stays in view while the rest scrolls. */
  .actions {
    position: sticky;
    bottom: 0;
    z-index: 1;
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    margin-top: auto;
    padding-bottom: var(--sp-3);
    background: var(--s2);
  }
  /* Wraps onto a second row in a narrow panel rather than squeezing the capsules together. */
  .buttons.bar {
    align-items: center;
    gap: var(--btn-gap);
  }
  /* Ask for changes and More stay together at the end, on a row of their own when narrow. */
  .bar .end {
    display: flex;
    gap: var(--btn-gap);
    margin-left: auto;
  }
  .bar .quiet {
    align-self: center;
  }
  .actions p {
    margin: 0;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-2);
  }
  .reject {
    color: var(--danger);
  }
  .check {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
  }
  input[type="checkbox"] {
    accent-color: var(--accent);
  }
  .field,
  .comment {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  .comment label {
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
  .comment button {
    align-self: flex-start;
  }
  .comment .remember {
    display: flex;
    gap: var(--sp-2);
    align-items: center;
  }
  input[type="text"],
  textarea {
    font: inherit;
    color: var(--text);
    padding: var(--sp-2) var(--sp-3);
    background: var(--s3);
    border: 0;
    border-radius: var(--radius);
  }
  .files {
    margin-top: var(--sp-3);
  }
  .scope-row {
    margin-top: var(--sp-3);
  }
  .others {
    margin-top: var(--sp-3);
  }
  .others summary {
    cursor: default;
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
  .others .hint {
    margin: var(--sp-2) 0 0;
  }
  .others .files {
    margin-top: var(--sp-2);
  }
  .scope-row + .files,
  .scope-row + .hint {
    margin-top: var(--sp-2);
  }
  .diff {
    min-width: 0;
    min-height: 0;
    overflow: hidden;
    background: var(--s1);
    border-top-left-radius: 10px;
  }
  .explained {
    display: flex;
    gap: var(--sp-2);
    align-items: baseline;
    margin: 0;
    padding: var(--sp-2) var(--sp-3);
    font-size: var(--fs-ui);
    color: var(--text-2);
    border-bottom: 1px solid var(--separator, transparent);
    user-select: text;
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  /* A narrow main area: one column that keeps the width, the diff right
     under the title and summary, so what Keep changes keeps is in sight
     above it; the comment to the agent comes last. */
  @container (max-width: 860px) {
    .detail {
      display: flex;
      flex-direction: column;
      overflow: auto;
    }
    .decide {
      display: contents;
    }
    .item-head {
      order: 0;
    }
    .diff {
      flex: none;
      order: 1;
      height: 45vh;
      min-height: 160px;
      margin-top: var(--sp-3);
      border-radius: 10px 10px 0 0;
    }
    .files {
      order: 2;
    }
    .comment {
      order: 3;
    }
    .actions {
      order: 4;
      padding-top: var(--sp-3);
      border-top: 1px solid var(--separator);
    }
  }
  /* Narrower still: the items become one compact row above the item, each its name and state. */
  @container (max-width: 560px) {
    .body {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: auto minmax(0, 1fr);
    }
    nav ul {
      display: flex;
      gap: var(--sp-1);
      overflow-x: auto;
      padding: var(--sp-1) var(--sp-3);
      scrollbar-width: thin;
    }
    nav li {
      flex: none;
    }
    /* Protected files and git changes keep their marker: shorter, never hidden. */
    nav .group,
    nav .count {
      display: none;
    }
    nav .entry {
      flex-direction: row;
      align-items: baseline;
      gap: var(--sp-2);
      max-width: 180px;
      padding: var(--sp-1) var(--sp-3);
    }
  }
  .marker.protected,
  p.protected {
    color: var(--danger);
    font-weight: 500;
  }
  .marker.protected,
  #inbox-git {
    background: color-mix(in srgb, var(--danger) 13%, transparent);
  }
  p.protected {
    margin: 0;
    font-size: var(--fs-ui);
  }
  /* Git hooks and config: nothing else on the item shows them. */
  #inbox-git {
    padding: var(--sp-2) var(--sp-3);
    border-radius: var(--radius);
  }
  @media (forced-colors: active) {
    .entry[aria-current="true"] {
      outline: 2px solid Highlight;
    }
    .marker,
    #inbox-git {
      border: 1px solid CanvasText;
    }
    input[aria-disabled="true"] {
      color: GrayText;
    }
  }
</style>
