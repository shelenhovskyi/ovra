<script lang="ts">
// The Coordinator page (docs/specs/redesign-list.md, track P): the centre
// when the pinned row is selected. A fixed header (More, and how much it
// decides alone when that is not Balanced), the conversation (the person's messages, the
// Coordinator's own answers (docs/specs/coordinator-answers.md), the tasks
// it started and its reports on them (docs/specs/coordinator-lead.md), and
// and the new-task box as the dock. What waits for the person is a card in
// the conversation, after the line that was last when it began to wait, and
// stays there; while none of it is in sight one slim line over the box brings
// it into view. What they answered stays as a quiet line in its place
// (owner, 2026-12-09, variant A).
// It never opens the side by itself (the rail on the window's edge does,
// on the project) and never shows a commit form. Lines that arrive while it
// is on screen are read. Mod+F finds words in the conversation; More copies
// or saves it as Markdown, and opens "Set up the Coordinator" (setup/) in
// place of the conversation.

import { tick, untrack } from "svelte";
import { SvelteMap, SvelteSet } from "svelte/reactivity";
import AgentText from "../agents/AgentText.svelte";
import { conversationCopy } from "../agents/copy-menu";
import EditSent from "../agents/EditSent.svelte";
import { markdownFileName, markdownOf } from "../agents/export";
import FindBar from "../agents/FindBar.svelte";
import { ConversationFind, findHere, listenForFind } from "../agents/find.svelte";
import { noteOf } from "../agents/inline";
import { chatLink, linkTo } from "../agents/links";
import MessageBar from "../agents/MessageBar.svelte";
import { plainChat } from "../agents/markdown";
import { findQuoted, outOfContext, showQuoted } from "../agents/quote";
import Reactions from "../agents/Reactions.svelte";
import ReplyPoint from "../agents/ReplyPoint.svelte";
import SaveMarkdown from "../agents/SaveMarkdown.svelte";
import SentAt from "../agents/SentAt.svelte";
import SentText from "../agents/SentText.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import ProjectTrust from "../agents/setup/ProjectTrust.svelte";
import { trustWaiting } from "../agents/setup/trust-state.svelte";
import { isEnded } from "../agents/status";
import { type NamedTask, namedTitles, TASK_LINK } from "../agents/task-links";
import { approvalQueue } from "../approvals/queue.svelte";
import { taskBoards } from "../board/boards.svelte";
import TurnOnAll from "../catalog/TurnOnAll.svelte";
import Centre from "../centre/Centre.svelte";
import { showCode } from "../code/show";
import { cards, factsOf } from "../home/cards";
import { reviewInbox } from "../inbox/reviews.svelte";
import { isApple } from "../keys/shortcut";
import { focusLost } from "../kit/focus-lost";
import { type FollowEnd, followEnd } from "../kit/follow-end";
import { afterEachFrame } from "../kit/frames";
import { rise } from "../kit/motion";
import NewLine from "../kit/NewLine.svelte";
import Pulse from "../kit/Pulse.svelte";
import ScrollMarks from "../kit/ScrollMarks.svelte";
import { WORD, type Word, word, wordStatus } from "../kit/status";
import UndoLine from "../kit/UndoLine.svelte";
import type { CoordinatorEntry, Note, Project, ReviewItem, SessionId } from "../lib/protocol";
import { openContextMenu } from "../menu/context-menu.svelte";
import { liveNeeds } from "../needs/live.svelte";
import { waitingTasks } from "../needs/queue";
import { needsWalk } from "../needs/walk.svelte";
import { lookQueue } from "../review/look-queue.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import type { IconName } from "../shell/icons";
import CommandRuns from "../task/CommandRuns.svelte";
import { taskCommands } from "../task/commands.svelte";
import { peeking, peekOutside, peeks } from "../viewers/peek.svelte";
import Answered from "./Answered.svelte";
import { actedOn, archivedSince, markActed } from "./archived";
import { awayWatch } from "./away.svelte";
import Box from "./Box.svelte";
import Decided from "./Decided.svelte";
import { coordinatorBox } from "./dock.svelte";
import { coordinatorBlocks } from "./export";
import MemoryPage from "./memory/MemoryPage.svelte";
import { coordinatorNotes, memoryPage } from "./memory/notes.svelte";
import PlanButton from "./memory/PlanButton.svelte";
import PlanOffer from "./memory/PlanOffer.svelte";
import { coordinatorPlans } from "./memory/plan.svelte";
import { ofProject } from "./of-project";
import Proposal from "./Proposal.svelte";
import Questions from "./Questions.svelte";
import { type Answered as AnsweredRow, answeredByYou, type Decided as DecidedRow, decided } from "./questions";
import {
  awayLine,
  awayNext,
  footnotes,
  itemWord,
  namedFeet,
  reportView,
  shownReports,
  sinceItems,
  startedAbove,
  withoutAway,
} from "./report";
import SetupNote from "./SetupNote.svelte";
import SetupPage from "./setup/SetupPage.svelte";
import { setupPage } from "./setup/team.svelte";
import { DECIDES, labelOf, settingWords } from "./setup/words";
import TaskLine from "./TaskLine.svelte";
import { coordinatorThread, firstUnread, NOT_NOW, openProposals, sinceFresh } from "./thread.svelte";
import { turnLine } from "./turn";
import WaitRow from "./WaitRow.svelte";
import { awayWords, type Said, waits } from "./waits";

const { transport, workspace } = useOvra();
const threads = coordinatorThread(transport);
const box = coordinatorBox(transport);
const sessions = agentSessions(transport);
const needs = liveNeeds(transport);
const reviews = reviewInbox(transport);
const notes = coordinatorNotes(transport);

const project = $derived(workspace.project);
const plans = coordinatorPlans(transport);
const keepsPlan = $derived(project ? plans.plan(project.id)?.on === true : false);
$effect(() => {
  if (project) plans.watch(project.id);
});
const all = $derived(project ? threads.entries(project.id) : []);
/** Tasks it started before a plan was ever set: from the second on, it offers to keep one, once. */
const offersPlan = $derived(
  project !== null &&
    plans.plan(project.id) !== null &&
    plans.mayOffer(project.id) &&
    all.filter((e) => e.kind === "started").length >= 2,
);
const commands = taskCommands(transport);
$effect(() => {
  if (project) void commands.load({ project: project.id }).catch(() => {});
});
/** The person's `!` commands, each after the line that was last when it ran. */
const runs = $derived(project ? commands.all({ project: project.id }) : []);
/** The person started over: the lines before stay, folded, until they ask for them. */
const fresh = $derived(sinceFresh(all));
/** What it remembers now: a "Remembered" line keeps its Forget while its note is there. */
const keptNotes = $derived(project ? notes.notes(project.id) : []);
/** The note just forgotten from its line, for Undo there. */
let forgotten = $state<Note | null>(null);
const hasRemembered = $derived(all.some((e) => e.kind === "remembered"));
$effect(() => {
  const id = project?.id;
  if (id && hasRemembered) untrack(() => void notes.load(id).catch(() => {}));
});
/** What the Coordinator archived for the person leaves the list, with each task's agents, once. */
$effect(() => {
  const id = project?.id;
  if (!id) return;
  const archived = archivedSince(all, actedOn(id));
  if (!archived) return;
  untrack(() => {
    for (const lead of archived.sessions)
      for (const session of [lead, ...sessions.workers(lead)]) sessions.hide(id, session);
    markActed(id, archived.last);
  });
});
let earlier = $state(false);
/** Shows the lines before the person started over, up to `MORE` of them drawn. */
function showEarlierConversation(): void {
  earlier = true;
  const at = all.findIndex((e) => e.id === fresh.fresh?.id);
  drawFrom = { project: project?.id ?? null, id: all[Math.max(0, at - MORE)]?.id ?? 0 };
}
/** The last line when the person started over in this window: Undo takes back the start over after it, until they write again. */
let undoable = $state<number | null>(null);
const entries = $derived(earlier ? all : fresh.now);
/** Commands run before the conversation's first line: after the greeting, unless earlier lines are folded away. */
const firstRuns = $derived(entries[0]?.id === all[0]?.id ? runs.filter((r) => r.after_seq === 0) : []);
/** Commands run after a line not here yet: at the end. */
const lastRuns = $derived(runs.filter((r) => r.after_seq > (entries.at(-1)?.id ?? 0)));
/** The Markdown a message was written in, for Copy as Markdown: the person's words and the Coordinator's answers. */
function sourceOf(key: string): string | null {
  const entry = entries.find((e) => String(e.id) === key);
  return entry && (entry.kind === "you" || entry.kind === "reply") ? entry.text : null;
}
const canUndo = $derived(
  fresh.fresh !== null && undoable !== null && fresh.fresh.id > undoable && !fresh.now.some((e) => e.kind === "you"),
);
const thinking = $derived(project ? threads.answering(project.id).length > 0 : false);
/** The answer being written now: it shows in place of Thinking as it comes. */
const streaming = $derived(project ? threads.partial(project.id) : null);
/** When the oldest line it answers now was sent: the Thinking line counts from there. */
const thinkingSince = $derived.by(() => {
  const ids = project ? threads.answering(project.id) : [];
  return entries.find((e) => ids.includes(e.id))?.at_ms;
});
/** A task of this project, or one an agent started elsewhere for one of its tasks: its asks show here too. */
const inProject = (lead: string) => ofProject(project?.id, sessions.byId.get(lead), sessions.roles.get(lead));
const waiting = $derived(project ? waits(needs.list, inProject) : []);
/** The project's tasks by title, newest last so it wins: a title in quotes in an answer links to its task. */
const named = $derived(
  new Map<string, NamedTask>(
    (project ? sessions.inProject(project.id) : [])
      .filter((s) => s.title)
      .map((s) => [s.title.trim(), { id: s.id, works: sessions.taskWorks(s.id) }]),
  ),
);
/** What answers given in the rows did, by task, until the page goes; a task that waits again drops it. */
const answered = new SvelteMap<string, Said & { key: string; after: number }>();
/** Rows the person opened: kept while an answer given in them goes through. */
const opened = new SvelteSet<string>();
$effect(() => {
  for (const wait of waiting) {
    const was = answered.get(wait.need.lead);
    if (was && was.key !== wait.need.key) answered.delete(wait.need.lead);
  }
});
/** Where each row first showed: a row that settles stays in its place, so nothing moves under the pointer. */
const firstAt = new Map<string, number>();
const rows = $derived.by(() => {
  const by = new Map(waiting.map((w) => [w.need.lead, w]));
  const leads = [...new Set([...by.keys(), ...answered.keys(), ...opened])];
  for (const lead of leads) if (!firstAt.has(lead)) firstAt.set(lead, firstAt.size);
  leads.sort((a, b) => (firstAt.get(a) ?? 0) - (firstAt.get(b) ?? 0));
  return leads.map((lead) => ({ lead, wait: by.get(lead) ?? null }));
});
const proposals = $derived(openProposals(entries));
/** Rows an answer given here settled: each a quiet line after the line that was last then. */
const isSettled = (row: { lead: string; wait: unknown }) => row.wait === null && answered.has(row.lead);
/** The project's open board questions for the person: their own rows, under what else waits. */
const asked = $derived(project ? needs.list.filter((n) => n.what === "question" && inProject(n.lead)) : []);
/** Waiting, not yet answered here: what to start, each task's ask and its questions. */
const waitingCount = $derived(proposals.length + rows.filter((row) => row.wait !== null).length + asked.length);
/**
 * Where each task's ask first showed: the line that was last when it began to wait. A row stays there, so nothing
 * moves under the pointer and the person's later lines go under it (owner, 2026-12-09, variant A).
 */
const anchorAt = new Map<string, number>();
/** The line something that began to wait at `since` goes after; the last line when nobody knows. */
function anchorOf(since: number | null): number {
  return since === null ? (entries.at(-1)?.id ?? 0) : lineAt(since);
}
/** What waits, by the line it goes after: each task's ask and the questions asked then. */
const placed = $derived.by(() => {
  const out = new Map<number, { rows: typeof rows; asked: typeof asked }>();
  const at = (id: number) => {
    const here = out.get(id) ?? { rows: [], asked: [] };
    out.set(id, here);
    return here;
  };
  for (const row of rows) {
    if (isSettled(row)) continue;
    let anchor = anchorAt.get(row.lead);
    if (anchor === undefined) {
      anchor = anchorOf(row.wait?.need.since ?? null);
      anchorAt.set(row.lead, anchor);
    }
    at(anchor).rows.push(row);
  }
  // A task's questions are one card, where its first one was asked: never split by a line that came between them.
  const first = new Map<string, number | null>();
  for (const need of asked) {
    const was = first.get(need.lead);
    first.set(
      need.lead,
      was === undefined ? need.since : was === null || need.since === null ? null : Math.min(was, need.since),
    );
  }
  for (const need of asked) at(anchorOf(first.get(need.lead) ?? null)).asked.push(need);
  return out;
});
/** The reports whose tasks hang under the Coordinator's words after them, by the reply's id (owner, 2026-12-09). */
const feet = $derived(footnotes(entries, shownReports(entries, true)));
const footed = $derived(new Set([...feet.values()].flat()));
/** The tasks whose lines stand under line `id` (its Started line, its report, or the reports hung under its words). */
function linedAt(id: number): Set<string> {
  const out = new Set<string>();
  const line = entries.find((e) => e.id === id);
  if (line?.kind === "started") out.add(line.session);
  for (const report of [id, ...(feet.get(id) ?? [])])
    for (const item of reportRows.get(report) ?? []) out.add(item.session);
  return out;
}
/** One row per task across the reports, in the latest that names it; what needs the person is in the rows of what waits. */
const reports = $derived(shownReports(entries, footed));
/** The report rows the away block sums up are said once, there (round 13, 3A). */
const reportRows = $derived(withoutAway(reports, entries, project ? (awayWatch.byProject[project.id] ?? null) : null));
/** Tasks whose Started line is right above a report: there it adds only what they did, not their title again. */
const beside = $derived(startedAbove(entries));
/** Tasks a reply names that no line under it shows yet: a line each, opening its latest report (owner, 2026-12-10). */
const namedUnder = $derived(
  namedFeet(
    entries,
    new Map([...named].map(([title, task]) => [title, task.id])),
    (text) => namedTitles(text, named),
    (reply) => {
      const shown = new Set<string>();
      for (const id of feet.get(reply) ?? []) {
        for (const item of reportRows.get(id) ?? []) shown.add(item.session);
        const under = entries.find((e) => e.id === id);
        if (under?.kind === "report") for (const s of under.working ?? []) shown.add(s);
      }
      return shown;
    },
  ),
);
/** When a task's latest report was, to open its conversation there. */
function lastReport(session: string): number | undefined {
  for (let n = entries.length - 1; n >= 0; n--) {
    const e = entries[n];
    if (e?.kind === "report" && e.items.some((i) => i.session === session)) return e.at_ms;
  }
  return undefined;
}
const boards = taskBoards(transport);
const approvals = approvalQueue(transport);
/** Each task's word now, as the task list says it: the lines under the Coordinator's own follow it. */
const live = $derived(
  new Map(
    project ? cards(factsOf(sessions, approvals, boards, project.id, needs.list)).map((c) => [c.id, c.word]) : [],
  ),
);
/** A task's word now; one the list no longer shows (closed) goes by its session, else by what a report said. */
function wordNow(session: string, said: Word | null = null): Word | null {
  const shown = live.get(session);
  if (shown) return shown;
  const info = sessions.byId.get(session);
  if (!info) return said;
  return word(wordStatus(info), sessions.reviews.get(session)?.state ?? null, null);
}
/**
 * The Started lines in a row hang under what the Coordinator said just
 * before them; a run that follows no words of its own stands apart, as a
 * line of its own. No fixed sentence leads it: the task's line says it
 * (owner, 2026-12-07: Ovra's own sentences are not in the person's language).
 */
const apart = $derived.by(() => {
  const out = new Set<number>();
  let first: CoordinatorEntry | undefined;
  let before: CoordinatorEntry | undefined;
  const close = () => {
    if (first && before?.kind !== "reply") out.add(first.id);
    first = undefined;
  };
  for (const entry of entries) {
    if (entry.kind === "started") {
      first ??= entry;
      continue;
    }
    close();
    before = entry;
  }
  close();
  return out;
});
/** What Ovra decided for the person after 30 minutes (opt-in), until put away; kept for this window. */
const seen = new SvelteSet<string>();
const decidedRows = $derived.by(() => {
  const tasks = new Map<string, string>();
  for (const [session, role] of sessions.roles)
    if (role.kind === "coordinator" && inProject(session)) tasks.set(role.task, session);
  return decided(boards.entries, tasks, seen, Date.now());
});
/** What the person decided here a moment ago (variant 8 A), each with Change or Undo, until its line fades. */
const answeredRows = $derived.by(() => {
  const tasks = new Map<string, string>();
  for (const [session, role] of sessions.roles)
    if (role.kind === "coordinator" && inProject(session)) tasks.set(role.task, session);
  return answeredByYou(boards.entries, tasks, seen, Date.now());
});

/** The line shown here that was last at `ms`; 0 before them all. */
function lineAt(ms: number): number {
  let id = 0;
  for (const entry of entries) {
    if (entry.at_ms > ms) break;
    id = entry.id;
  }
  return id;
}
/** What the person or Ovra decided, by the line it follows: said where it happened, not gathered at the end. */
const quiet = $derived.by(() => {
  const out = new Map<number, { settled: SessionId[]; decided: DecidedRow[]; answered: AnsweredRow[] }>();
  const at = (id: number) => {
    const here = out.get(id) ?? { settled: [], decided: [], answered: [] };
    out.set(id, here);
    return here;
  };
  const from = entries[0]?.at_ms ?? 0;
  for (const row of rows)
    if (isSettled(row)) at(answered.get(row.lead)?.after ?? 0).settled.push(row.lead as SessionId);
  for (const row of decidedRows) if (row.at >= from) at(lineAt(row.at)).decided.push(row);
  // An answer stands where its question was asked, never at the end, away from it (owner, 2026-12-10).
  for (const row of answeredRows) if (row.at >= from) at(lineAt(row.question.at_ms ?? row.at)).answered.push(row);
  return out;
});

/** The task's items Ovra kept itself (On its own, or Keep changes: Automatically): its report says so, with Undo. */
function keptForYou(task: string): ReviewItem[] {
  return reviews.items.filter(
    (i) =>
      i.auto_kept &&
      i.state === "approved" &&
      (sessions.roles.get(i.session) as { task?: string } | undefined)?.task === task,
  );
}

async function undoKept(items: readonly ReviewItem[]): Promise<void> {
  for (const item of items) if (!(await reviews.undoKeep(item.id))) error = "Could not undo it. Try again.";
}

/** After an answer, the focus goes to the next thing that waits, else to the box. */
function focusNext(): void {
  void tick().then(() => {
    const next = document.querySelector<HTMLElement>(
      '[data-testid="coordinator-waits"] :is([data-testid="coordinator-proposal"] button, [data-row], button)',
    );
    if (next) next.focus();
    else field?.focus();
  });
}

let talk = $state<HTMLElement>();
let field = $state<Box>();
/** Set up or Plan and memory was open: going back gives the message box the focus it left on the body. */
let pageOpen = false;
$effect(() => {
  if (setupPage.open || memoryPage.open) {
    pageOpen = true;
    return;
  }
  if (!pageOpen) return;
  pageOpen = false;
  const timer = setTimeout(() => {
    if (focusLost()) field?.focus();
  }, 0);
  return () => clearTimeout(timer);
});
/** The frame's scrolling body. */
const scroller = $derived(talk?.closest<HTMLElement>('[data-testid="centre-body"]') ?? null);

$effect(() => {
  const id = project?.id ?? null;
  if (!id) return;
  untrack(() => {
    threads.watch(id);
    // The titles of the tasks it started, and what of them waits.
    sessions.show(id).catch(() => {});
    box.project = id;
    threads.onScreen = id;
    answered.clear();
    opened.clear();
    firstAt.clear();
    anchorAt.clear();
    earlier = false;
    undoable = null;
  });
  return () => {
    if (threads.onScreen === id) threads.onScreen = null;
  };
});

// A project that opens (or a reload) leaves the focus nowhere: the page's box takes it, so typing
// goes there. Focus that something else holds stays.
$effect(() => {
  if (!project?.id) return;
  void tick().then(() => {
    const at = document.activeElement;
    if (!at || at === document.body) field?.focus();
  });
});

/** The first line the person had not read as the page opened: a "New" line goes above it while it shows. */
let unseen = $state<{ project: string; id: number } | null>(null);
// On screen, every line is read: the row goes quiet.
$effect(() => {
  const id = project?.id;
  // Behind another app the lines wait: "New" goes above them when the person is back.
  if (!id || threads.unread(id) === 0 || !threads.looking) return;
  untrack(() => {
    // A "New" line that still stands keeps its place; one the person wrote past gives way to the next.
    if (unseen?.project === id && newAt !== null) return;
    const first = firstUnread(threads.entries(id), threads.unread(id));
    unseen = first === null ? null : { project: id, id: first };
  });
  void threads.read(id);
});
/** The line "New" goes above; none once the person wrote after it. */
const newAt = $derived.by(() => {
  const at = unseen?.project === project?.id ? unseen?.id : undefined;
  if (at === undefined || entries.some((e) => e.kind === "you" && e.id > at)) return null;
  return at;
});

/**
 * At the end of the conversation: what comes or grows there stays in view. The moment the person
 * moves up to read (wheel, keys, scroll bar), it is left alone, until they are back at the end.
 */
let follower: FollowEnd | null = null;
$effect(() => {
  const body = scroller;
  if (!body) return;
  const f = followEnd(body);
  follower = f;
  return () => {
    f.destroy();
    if (follower === f) follower = null;
  };
});

// A card that opens or grows at the end (an approval with its Allow and Deny) keeps the end in view.
$effect(() => {
  const body = scroller;
  const log = talk;
  if (!body || !log || typeof ResizeObserver === "undefined") return;
  const observer = new ResizeObserver(() => {
    follower?.keep();
    measureWaits();
  });
  observer.observe(log);
  return () => observer.disconnect();
});

// The page opens at the bottom and new lines show there; a line asked for ("From your message") is
// brought into view and focused instead.
let drawn = 0;
/** The project whose lines `drawn` counts: another project's conversation opens at its own end. */
let drawnFor: string | null = null;
/** The person's latest line already brought into view. */
let lastMine = 0;
$effect(() => {
  // What waits is the last line: its rows count as lines too.
  const count = entries.length + rows.length + asked.length + decidedRows.length;
  const shown = threads.shown;
  const id = project?.id ?? null;
  if (id !== drawnFor) {
    drawnFor = id;
    drawn = 0;
    lastMine = 0;
  }
  // A chat opens at its latest lines, and moves only when a new one comes, unless the person
  // scrolled up to read; their own line always brings the view down.
  const first = drawn === 0;
  const grew = count > drawn;
  drawn = count;
  // The person's newest line, even when an answer to it came in the same moment.
  const last = entries.filter((e) => e.kind === "you").at(-1);
  const mine = last !== undefined && last.id > lastMine;
  if (mine) lastMine = last.id;
  if ((!grew || !(first || (follower?.following ?? true) || mine)) && shown === null) return;
  void tick().then(() => {
    if (shown !== null) {
      const line = scroller?.querySelector<HTMLElement>(`[data-entry="${shown}"]`);
      if (!line) return;
      threads.shown = null;
      follower?.stop();
      line.scrollIntoView?.({ block: "center" });
      line.focus();
    } else if (!(first && openAtNew())) {
      follower?.toEnd();
    }
  });
});

/** Where what waits is while none of it is in sight, above or below; null while some of it shows or nothing waits. */
let hidden = $state<"up" | "down" | null>(null);
/** Measures whether a waiting card shows in the conversation's frame. */
function measureWaits(): void {
  const body = scroller;
  const cards = talk ? [...talk.querySelectorAll<HTMLElement>("[data-waits]")] : [];
  if (!body || cards.length === 0) {
    hidden = null;
    return;
  }
  const frame = body.getBoundingClientRect();
  const seen = cards.some((card) => {
    const box = card.getBoundingClientRect();
    return box.bottom > frame.top && box.top < frame.bottom;
  });
  hidden = seen ? null : (cards[0]?.getBoundingClientRect().bottom ?? 0) <= frame.top ? "up" : "down";
}
$effect(() => {
  const body = scroller;
  if (!body) return;
  void waitingCount;
  void tick().then(measureWaits);
  body.addEventListener("scroll", measureWaits, { passive: true });
  return () => body.removeEventListener("scroll", measureWaits);
});
/** The first card that waits comes into view, and its first control takes the focus. */
function showWaiting(): void {
  const body = scroller;
  const cards = talk ? [...talk.querySelectorAll<HTMLElement>("[data-waits]")] : [];
  const card = hidden === "down" ? cards[0] : cards.at(-1);
  if (!body || !card) return;
  follower?.stop();
  card.scrollIntoView?.({ block: "nearest" });
  card.querySelector<HTMLElement>("button, textarea, [tabindex='0']")?.focus({ preventScroll: true });
  measureWaits();
}

/** Room left above the "New" line when the conversation opens at it. */
const NEW_ROOM_PX = 16;
/** Opens the conversation at its "New" line, near the top, when what came since does not fit under it. */
function openAtNew(): boolean {
  const body = scroller;
  const line = untrack(() => newAt) === null ? null : body?.querySelector<HTMLElement>("[data-testid=new-divider]");
  if (!body || !line) return false;
  const top = line.getBoundingClientRect().top - body.getBoundingClientRect().top + body.scrollTop - NEW_ROOM_PX;
  if (top + body.clientHeight >= body.scrollHeight - 1) return false;
  follower?.stop();
  body.scrollTop = Math.max(0, top);
  return true;
}

/**
 * "While you were away" (round 13, 3A): `awayWatch` notices a break on any page; this page draws it once per project
 * and break, the next time it shows that project. Kept by project: the page stays when the person picks another
 * project, and one project's reports and line ids never show in another's conversation.
 */
const away = $derived(project ? (awayWatch.byProject[project.id] ?? null) : null);
const awayDone = $derived(away?.done ?? []);
const awayBefore = $derived(away?.before ?? null);

/**
 * A long conversation opens with its last `SOON` lines, about a screen, and draws up to its last
 * `FIRST` a few at a time after each frame; older lines come as the person scrolls up, presses "Show
 * earlier messages" or finds in it. Drawing every line of forty long answers took ~170 ms each
 * time the page opened (tests/e2e/ux/switch.ts).
 */
const SOON = 15;
const FIRST = 60;
const MORE = 60;
/** Closer than this to the top, older lines are drawn. */
const EARLIER_PX = 400;
/** The first line drawn in `project`'s conversation, by id, once its first frame is on screen: new lines join below. */
let drawFrom = $state.raw<{ project: string | null; id: number }>({ project: null, id: 0 });
/** The lowest line that must be drawn: the "New" line's, the break's, or one asked for. */
const needed = $derived.by(() => {
  let low = Number.POSITIVE_INFINITY;
  for (const id of [newAt, awayBefore, threads.shown]) if (id !== null) low = Math.min(low, id);
  return low;
});
/** Where in `entries` the drawn lines start. */
const fromAt = $derived.by(() => {
  const set = drawFrom.project === (project?.id ?? null) ? drawFrom.id : null;
  let at = set === null ? Math.max(0, entries.length - SOON) : entries.findIndex((e) => e.id >= set);
  if (at < 0) at = entries.length;
  if (needed !== Number.POSITIVE_INFINITY) {
    const need = entries.findIndex((e) => e.id >= needed);
    if (need >= 0) at = Math.min(at, need);
  }
  return at;
});
const drawnEntries = $derived(fromAt > 0 ? entries.slice(fromAt) : entries);
/** What waits after a line not drawn: first among the drawn lines, as it is above them all. */
const waitsAbove = $derived.by(() => {
  const first = drawnEntries[0]?.id;
  if (fromAt === 0 || first === undefined) return [0];
  return [...placed.keys()].filter((id) => id < first).sort((a, b) => a - b);
});

/** Draws lines from `entries[at]` on, and keeps what the person reads where it was. */
function drawFromAt(at: number): void {
  const body = scroller;
  const before = body ? { top: body.scrollTop, height: body.scrollHeight } : null;
  drawFrom = { project: project?.id ?? null, id: entries[Math.max(0, at)]?.id ?? 0 };
  void tick().then(() => {
    if (!body || !before) return;
    // Chromium keeps the reading in place on its own (scroll anchoring); WebKit does not.
    if (Math.abs(body.scrollTop - before.top) < 1) body.scrollTop = before.top + body.scrollHeight - before.height;
  });
}

function showEarlier(): void {
  if (fromAt > 0) drawFromAt(fromAt - MORE);
}

// Drawn with its last `SOON` lines, the conversation draws the rest of its first `FIRST`, `SOON`
// more after each frame; all at once when those do not fill the page.
/** Whether the conversation has come: until then there is nothing to draw first. */
const any = $derived(entries.length > 0);
$effect(() => {
  const id = project?.id ?? null;
  const body = scroller;
  if (!body || !any || untrack(() => drawFrom.project) === id) return;
  if (untrack(() => fromAt) === 0 || body.scrollHeight <= body.clientHeight) {
    untrack(() => drawFromAt(Math.min(fromAt, entries.length - FIRST)));
    return;
  }
  untrack(() => drawFromAt(fromAt));
  return afterEachFrame(() => {
    if (drawFrom.project !== id || fromAt === 0 || entries.length - fromAt >= FIRST) return false;
    drawFromAt(Math.max(fromAt - SOON, entries.length - FIRST));
    return true;
  });
});
$effect(() => {
  const body = scroller;
  if (!body) return;
  const near = () => {
    if (fromAt > 0 && body.scrollTop < EARLIER_PX) showEarlier();
  };
  body.addEventListener("scroll", near, { passive: true });
  return () => body.removeEventListener("scroll", near);
});
const looks = lookQueue(transport);
/** The block's one next step, by what is true now. */
const awayStep = $derived(
  awayNext(awayDone, waitingTasks(needs.list) > 0, (item) => wordNow(item.session, itemWord(item)) ?? itemWord(item)),
);
function awayGo(): void {
  const step = awayStep;
  if (step?.kind === "needs") void needsWalk(transport).go(workspace);
  else if (step?.kind === "look") looks.look(step.session);
  else if (step) workspace.openTask(step.session);
}
/**
 * How long the person was away and the tasks done, failed or ready from `since` to `until`, when they came back:
 * only that, however long after it this page shows the project (2026-12-09: a pile of what settled while the person
 * worked on other pages read as the Coordinator keeping silent).
 */
function cameBack(list: readonly CoordinatorEntry[], since: number, until: number, words: string): void {
  if (!project) return;
  const done = sinceItems(list, since, until);
  const before = list.find((e) => e.at_ms >= since)?.id ?? null;
  if (done.length === 0) delete awayWatch.byProject[project.id];
  else awayWatch.byProject[project.id] = { words, from: since, to: until, done, before };
}
$effect(() => {
  const id = project?.id;
  if (!id || !awayWatch.last || !threads.loaded(id)) return;
  untrack(() => {
    const taken = awayWatch.take(id);
    if (taken) cameBack(all, taken.from, taken.to, taken.words);
  });
});

/**
 * The same line when the person comes back to Ovra itself after a break (ADR 0034, "Since you left"): from when they
 * last read the conversation to when this window opened, once per project while this page is open. Read in this
 * window, or read long ago but in Ovra since: no break.
 */
const greeted = new Set<string>();
$effect(() => {
  const id = project?.id;
  const readAt = id ? threads.readAt(id) : null;
  if (!id || readAt === null || greeted.has(id)) return;
  greeted.add(id);
  untrack(() => {
    const opened = awayWatch.openedAt;
    const words = awayWords(opened - readAt);
    if (words && sinceItems(all, readAt, opened).length > 0) cameBack(all, readAt, opened, words);
  });
});

/** A next step pressed: sent to the Coordinator as the person's own message. */
let nextSent = $state(false);
async function sendNext(step: string): Promise<void> {
  if (!project || nextSent) return;
  nextSent = true;
  try {
    await sessions.tellCoordinator(project.id, step);
  } finally {
    nextSent = false;
  }
}

/** A link in an answer: a web page in the browser, a project file in the editor. */
function openLink(href: string): void {
  if (href.startsWith(TASK_LINK)) {
    const session = href.slice(TASK_LINK.length);
    workspace.openTask(session, lastReport(session));
    return;
  }
  const link = chatLink(href, project?.root ?? null, project?.root ?? null);
  if (link?.kind === "web") void transport.call({ method: "open.url", params: { url: link.url } }).catch(() => {});
  else if (link?.kind === "outside") peekOutside(transport, link.path, link.line);
  else if (link?.kind === "file") {
    const { path, line } = link;
    const beside = () => {
      showCode(workspace, "files");
      workspace.openFile(path, "view", line ? { line, from: 0, to: 0 } : undefined);
    };
    // With the side closed, a file shows over the conversation (viewers/peek.svelte.ts).
    const id = project?.id;
    if (!id || !peeks(workspace)) {
      beside();
      return;
    }
    peeking.show({
      path,
      line,
      read: async () => (await transport.call({ method: "fs.read_file", params: { project: id, path } })).data,
      project: id,
      beside,
    });
  }
}

function titleOf(session: string): string {
  return sessions.byId.get(session)?.title || "the task";
}

/** Stops the answer being written and the ones waiting for it; the box stays the person's. */
function stopAnswer(): void {
  if (!project) return;
  void transport.call({ method: "coordinator.stop", params: { project: project.id } }).catch(() => {});
  field?.focus();
}

/** Stops the task a check-in asked about (More settings, "Check in after"). */
/** Proposals the person applied, by their line. */
const applied = $derived(new Set(all.flatMap((e) => (e.kind === "applied" ? [e.settings] : []))));
let applyError = $state<string | null>(null);

async function applySettings(id: number): Promise<void> {
  applyError = null;
  if (!project) return;
  const time_zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  try {
    await transport.call({ method: "coordinator.apply_settings", params: { project: project.id, id, time_zone } });
  } catch (e) {
    applyError = e instanceof Error ? e.message : String(e);
  }
}

function stopTask(task: string): void {
  void transport.call({ method: "orchestration.stop", params: { task } }).catch(() => {});
}

const find = new ConversationFind(
  () => talk ?? null,
  () => {
    if (fromAt > 0) drawFrom = { project: project?.id ?? null, id: 0 };
    return tick();
  },
);
$effect(() => listenForFind(() => talk?.closest<HTMLElement>('[data-testid="centre"]') ?? null, find, isApple()));
$effect(() => {
  findHere.current = find;
  return () => {
    if (findHere.current === find) findHere.current = null;
    find.close();
  };
});
// Another project's conversation: the bar starts over.
$effect(() => {
  void project?.id;
  return () => find.close();
});

let moreButton = $state<HTMLButtonElement>();
let saving = $state(false);
// The setup page shows in place of the conversation until the person goes back or leaves the page.
$effect(() => () => {
  setupPage.open = false;
  memoryPage.open = false;
});
let done = $state<string | null>(null);
let error = $state<string | null>(null);
let doneTimer: ReturnType<typeof setTimeout> | undefined;
$effect(() => () => clearTimeout(doneTimer));

function said(text: string): void {
  done = text;
  clearTimeout(doneTimer);
  doneTimer = setTimeout(() => (done = null), 4000);
}

/** The conversation as Markdown, made when asked. */
function markdown(): string {
  const name = project?.name ?? "the project";
  return markdownOf(
    `Coordinator, ${name}`,
    `Coordinator conversation in ${name}`,
    coordinatorBlocks(entries, titleOf),
    new Date(),
  );
}

async function copy(): Promise<void> {
  error = null;
  try {
    await navigator.clipboard.writeText(markdown());
    said("Copied as Markdown");
  } catch (err) {
    error = err instanceof Error ? err.message : String(err);
  }
}

/** Starts the conversation over at once: nothing is deleted, and Undo or Show earlier brings it back. */
async function startOver(): Promise<void> {
  if (!project) return;
  const id = project.id;
  error = null;
  earlier = false;
  // Its line may come after the answer: Undo waits for any start over after the last line now.
  undoable = all.at(-1)?.id ?? null;
  try {
    await threads.startOver(id);
  } catch (err) {
    undoable = null;
    error = err instanceof Error ? err.message : String(err);
  }
  field?.focus();
}

async function undo(): Promise<void> {
  const id = fresh.fresh?.id;
  if (!project || id === undefined) return;
  undoable = null;
  await threads.undoStartOver(project.id, id).catch((err: unknown) => {
    error = err instanceof Error ? err.message : String(err);
  });
}

async function forget(id: number): Promise<void> {
  const note = keptNotes.find((n) => n.id === id);
  if (!project || !note) return;
  forgotten = note;
  await notes.forget(project.id, note).catch(() => {
    forgotten = null;
    error = "Could not forget it. Try again.";
  });
}

async function unforget(): Promise<void> {
  const note = forgotten;
  forgotten = null;
  if (project && note)
    await notes.unforget(project.id, note).catch(() => {
      error = "Could not bring it back. Try again.";
    });
}

function more(): void {
  const box = moreButton?.getBoundingClientRect();
  openContextMenu({ x: box?.left ?? 0, y: box?.bottom ?? 0, returnFocus: moreButton ?? null }, [
    {
      label: "Set up the Coordinator…",
      run: () => {
        setupPage.open = true;
      },
    },
    {
      label: keepsPlan ? "Plan and memory" : "What it remembers",
      run: () => memoryPage.show(keepsPlan ? "plan" : "memory"),
    },
    // Trusted settings have no card on the page: they open from here (owner, 2026-12-09).
    ...(trustWaiting.trusted ? [{ label: "Project's Claude settings", run: () => trustWaiting.open?.() }] : []),
    { label: "New conversation", disabled: fresh.now.length === 0, run: () => void startOver() },
    { label: "Find in conversation", keys: "Mod+F", run: () => void find.show() },
    { label: "Copy as Markdown", run: () => void copy() },
    {
      label: "Save as Markdown…",
      run: () => {
        saving = true;
      },
    },
  ]);
}

/**
 * The next message answers `quote` (agents/quote.ts): it shows above the box, which takes the focus. A
 * passage above a New conversation line goes in full (a whole answer in its own Markdown): the Coordinator
 * no longer has it.
 */
function replyTo(quote: string, whole = quote): void {
  box.composer.replyTo(quote, talk && outOfContext(talk, quote) ? whole : null);
  field?.focus();
}

/** Shows the passage a sent message quoted, opening the earlier conversation when it is there. */
async function showQuote(quote: string, sentAt: HTMLElement): Promise<void> {
  if (!talk) return;
  let found = findQuoted(talk, quote, sentAt);
  if (!found && fresh.fresh && !earlier) {
    earlier = true;
    await tick();
    found = findQuoted(talk, quote, sentAt);
  }
  if (!found) return;
  follower?.stop();
  showQuoted(found);
}

async function start(reply_to: number): Promise<void> {
  if (!project) return;
  try {
    await threads.start(project.id, reply_to);
    focusNext();
  } catch {
    error = "Could not start it. Try again.";
  }
}

/** The person reacts to the Coordinator's line `id`, or takes it back. */
async function react(id: number, emoji: string, on: boolean): Promise<void> {
  if (!project) return;
  try {
    await threads.react(project.id, id, emoji, on);
  } catch {
    error = "Could not react. Try again.";
  }
}

/** The person's line being edited in place. */
let editing = $state<number | null>(null);

async function edit(id: number, text: string): Promise<void> {
  editing = null;
  if (!project) return;
  try {
    await threads.edit(project.id, id, text);
  } catch {
    error = "Could not edit. Try again.";
  }
}

async function notNow(reply_to: number): Promise<void> {
  if (!project) return;
  try {
    await threads.notNow(project.id, reply_to);
    focusNext();
  } catch {
    error = "Could not do it. Try again.";
  }
}

/** Puts the focus in the dock (`Mod+N` on this page). */
export function focus(): void {
  field?.focus();
}
</script>


{#if project && setupPage.open}
  <SetupPage {project} />
{:else if project && memoryPage.open}
  <MemoryPage {project} />
{:else if project}
  {@const decides = threads.decides(project.id)}
  <!-- Its title shows again (owner, 2026-12-07); the top bar names the project. -->
  <Centre label="Coordinator" place="coordinator:{project?.id ?? ''}">
    {#snippet actions()}
      <!-- The way into the plan while it is kept. -->
      <PlanButton project={project.id} />
      <!-- How much it decides alone (ADR 0028), only when it is not Balanced: it opens the setup page. -->
      {#if decides !== "balanced"}
        <button
          type="button"
          class="btn quiet sm"
          data-testid="coordinator-decides-word"
          title="Decides alone: {labelOf(DECIDES, decides)}. Change it in Set up the Coordinator."
          onclick={() => (setupPage.open = true)}>{labelOf(DECIDES, decides)}</button
        >
      {/if}
      <span class="more">
        <button
          type="button"
          class="btn quiet icon"
          aria-label="More"
          aria-haspopup="menu"
          title="More"
          data-testid="coordinator-more"
          bind:this={moreButton}
          onclick={more}><Icon name="more" /></button
        >
        {#if saving}
          <div class="save-place">
            <SaveMarkdown
              project={project.id}
              name={markdownFileName(`coordinator ${project.name}`)}
              text={markdown}
              onclose={() => (saving = false)}
              onsaved={(path) => {
                saving = false;
                said(`Saved as ${path}`);
              }}
            />
          </div>
        {/if}
        {#if error}<span class="more-note error" role="alert">{error}</span>
        {:else if done}<span class="more-note" role="status" data-testid="coordinator-more-done">{done}</span>{/if}
      </span>
    {/snippet}
    {#snippet body()}
      {#if find.open}<div class="find-place"><div class="find-bar"><FindBar {find} /></div></div>{/if}
      <!-- The project's own Claude settings wait for a decision: its card is the first thing here. -->
      <div class="notes">
        <div class="trust"><ProjectTrust onaway={() => field?.focus()} /></div>
        <!-- Once trusted, the project's .mcp.json servers turn on with one press. -->
        <div class="trust"><TurnOnAll {transport} {project} /></div>
        <SetupNote />
      </div>
      <!-- A log holds the list: a list itself cannot be a log (its items would lose their list).
           A click in it takes the focus (no tab stop), so Mod+A there selects the conversation (data-page-keys). -->
      <div
        role="log"
        aria-label="Conversation with the Coordinator"
        tabindex="-1"
        data-page-keys="a"
        bind:this={talk}
        data-reply-items
        {@attach (el) => conversationCopy(el, sourceOf)}
      >
        <ol class="talk">
          <li class="said">
            <!-- The page is the Coordinator's: its greeting needs no name above it, but a screen reader hears who speaks. -->
            <p class="visually-hidden">Coordinator</p>
            <!-- Only before the first line: after it the conversation has its own language, and Ovra's sentence would break it (owner, 2026-12-07). -->
            {#if all.length === 0}<p data-testid="coordinator-greeting">Ask a question or give me a task.</p>{/if}
            {#if fresh.fresh && !earlier}
              <p class="fresh-row" data-testid="coordinator-fresh">
                <button type="button" class="btn quiet sm" onclick={showEarlierConversation}>Show earlier conversation</button>
                {#if canUndo}<button type="button" class="btn quiet sm" onclick={() => void undo()}>Undo</button>{/if}
              </p>
            {/if}
          </li>
          {#if fromAt > 0}
            <li class="earlier">
              <button type="button" class="btn quiet sm" data-testid="coordinator-show-earlier" data-find-skip onclick={showEarlier}
                >Show earlier messages</button
              >
            </li>
          {:else}
            {#if firstRuns.length > 0}<li class="ran"><CommandRuns runs={firstRuns} agent="the Coordinator" /></li>{/if}
            {@render quietAt(0)}
          {/if}
          {#each waitsAbove as id (id)}{@render waitsAt(id)}{/each}
          {#each drawnEntries as entry (entry.id)}
            {#if entry.id === newAt}<NewLine />{/if}
            {#if away && entry.id === awayBefore}{@render awayBlock()}{/if}
            {#if entry.kind === "fresh"}
              <li class="divider" data-entry={entry.id} tabindex="-1" data-testid="coordinator-divider" data-forgets>
                <p>New conversation</p>
              </li>
            {:else if entry.kind === "planned"}
              <li class="said" data-entry={entry.id} tabindex="-1" data-testid="coordinator-planned" in:rise>
                <p class="said-text">
                  {@render mark("rules", "Plan:")}{entry.text}
                  <button type="button" class="name" onclick={() => memoryPage.show("plan")}>Change</button>
                </p>
              </li>
            {:else if entry.kind === "check_in"}
              {@const status = sessions.byId.get(entry.session)?.status}
              <li class="said" data-entry={entry.id} tabindex="-1" data-testid="coordinator-check-in" in:rise>
                <p class="who">Coordinator</p>
                <p class="said-text">
                  {@render mark("clock", "Still working:")}{@render name(entry.session)}
                  {entry.hours} h
                  {#if status && !isEnded(status)}<button type="button" class="name" onclick={() => stopTask(entry.task)}
                      >Stop</button
                    >{/if}
                </p>
              </li>
            {:else if entry.kind === "step"}
              <li class="said" data-entry={entry.id} tabindex="-1" data-testid="coordinator-step" in:rise>
                <p class="who">Coordinator</p>
                <p class="said-text">
                  <button type="button" class="name" onclick={() => workspace.openTask(entry.session)}
                    >{titleOf(entry.session)}</button
                  >: {entry.step} {entry.done}/{entry.of}
                </p>
              </li>
            {:else if entry.kind === "settings"}
              <li class="said" data-entry={entry.id} tabindex="-1" data-testid="coordinator-settings" in:rise>
                <p class="who" data-copy-skip>Coordinator</p>
                <ul class="lines">
                  {#each entry.changes as change (change.key)}<li>{settingWords(change)}</li>{/each}
                </ul>
                {#if applied.has(entry.id)}
                  <p class="said-text" data-testid="settings-applied">{@render mark("check", "Applied")}</p>
                {:else}
                  <p>
                    <button type="button" class="btn sm" onclick={() => void applySettings(entry.id)}>Apply</button>
                  </p>
                  {#if applyError}<p class="said-text" role="alert">{applyError}</p>{/if}
                {/if}
              </li>
            {:else if entry.kind === "next"}
              <!-- Only the latest steps stay: a later message or later steps make them stale (owner, 2026-12-08). -->
              {@const stale = entries.some((e) => (e.kind === "you" || e.kind === "next") && e.id > entry.id)}
              {#if !stale}
                <li class="said next" data-entry={entry.id} tabindex="-1" data-testid="coordinator-next" in:rise>
                  {#each entry.steps as step (step)}
                    <button type="button" class="btn sm" disabled={nextSent} onclick={() => void sendNext(step)}
                      >{step}</button
                    >
                  {/each}
                </li>
              {/if}
            {:else if entry.kind === "applied" || entry.kind === "lesson"}
            {:else if entry.kind === "digest"}
              <li class="said" data-entry={entry.id} tabindex="-1" data-testid="coordinator-digest" in:rise>
                <p class="who">Coordinator</p>
                <p class="said-text">
                  {@render mark("check", "Tasks settled:")}{entry.settled}
                  {#if entry.waiting > 0}<span class="then">{@render mark("person", "Wait for you:")}{entry.waiting}</span>{/if}
                </p>
              </li>
            {:else if entry.kind === "remembered"}
              {@const keptNote = keptNotes.find((n) => n.id === entry.note)}
              {@const kept = keptNote !== undefined}
              {@const lesson = keptNote?.kind === "lesson"}
              {@const known = notes.loaded(project.id)}
              <li class="said" data-entry={entry.id} tabindex="-1" data-testid="coordinator-remembered" in:rise>
                {#if forgotten?.id === entry.note}
                  <UndoLine
                    text="{forgotten.kind === 'lesson' ? 'Discarded' : 'Forgot'} “{entry.text}”."
                    onundo={() => void unforget()}
                  />
                {:else}
                  <p class="said-text remembered" class:gone={known && !kept}>
                    {@render mark(lesson ? "sparkles" : "pin", lesson ? "Lesson:" : "Remembered:")}“{entry.text}”
                    {#if kept}<button type="button" class="name" onclick={() => void forget(entry.note)}
                        >{lesson ? "Discard" : "Forget"}</button
                      >{/if}
                  </p>
                {/if}
              </li>
            {:else if entry.kind === "reacted" || entry.kind === "edited"}
              <!-- The person's yes by a reaction, or an edit: the line it answers says it. -->
            {:else if entry.kind === "you" && editing === entry.id}
              <li class="you editing" data-entry={entry.id} tabindex="-1">
                <EditSent text={entry.text} oncancel={() => (editing = null)} onsave={(text) => void edit(entry.id, text)} />
              </li>
            {:else if entry.kind === "you"}
              <li class="you" data-entry={entry.id} data-copy-message={entry.id} data-mark="mine" tabindex="-1" in:rise>
                <span class="visually-hidden">{"You: "}</span><SentText
                  text={entry.text}
                  note={noteOf(entry.context)}
                  onquote={showQuote}
                  onopen={(path) => openLink(linkTo(path))}
                /><MessageBar
                  {sourceOf}
                  onreply={() => replyTo(plainChat(entry.text), entry.text)}
                  onedit={fresh.fresh && entry.id < fresh.fresh.id ? undefined : () => (editing = entry.id)}
                /><SentAt at={entry.at_ms} end edited={entry.edited} />
              </li>
              {#if entry.reactions?.length}<li class="reacted">
                  <Reactions reactions={entry.reactions} agent="Coordinator" mine />
                </li>{/if}
            {:else if entry.kind === "reply"}
              <li class="said" data-entry={entry.id} data-copy-message={entry.id} tabindex="-1" data-testid="coordinator-reply" in:rise>
                <p class="who" data-copy-skip>Coordinator</p>
                <AgentText text={entry.text} onlink={openLink} fold tasks={named} />
                <Reactions
                  reactions={entry.reactions ?? []}
                  agent="Coordinator"
                  onreact={(emoji, on) => void react(entry.id, emoji, on)}
                />
                <!-- After the answer, so it reads in order; drawn over its top right corner, shown on hover or focus. -->
                <MessageBar
                  {sourceOf}
                  onreact={(emoji) => void react(entry.id, emoji, true)}
                  onreply={() => replyTo(plainChat(entry.text), entry.text)}
                />
                <SentAt at={entry.at_ms} />
              </li>
              {#each feet.get(entry.id) ?? [] as id (id)}
                {@const under = entries.find((e) => e.id === id)}
                {#if under?.kind === "report"}{@render report(under, true)}{/if}
              {/each}
              {@const extra = namedUnder.get(entry.id) ?? []}
              {#if extra.length > 0}
                <li class="said line" tabindex="-1" data-testid="coordinator-named">
                  <p class="who" data-copy-skip>Coordinator</p>
                  <ul class="lines">
                    {#each extra as foot (foot.session)}
                      <li>
                        <TaskLine
                          title={titleOf(foot.session)}
                          word={wordNow(foot.session)}
                          onclick={() => workspace.openTask(foot.session, foot.at_ms)}
                        />
                      </li>
                    {/each}
                  </ul>
                </li>
              {/if}
            {:else if entry.kind === "started"}
              {@const session = entry.session}
              <li class="said" class:line={!apart.has(entry.id)} data-entry={entry.id} tabindex="-1" in:rise>
                <p class="who" data-copy-skip>Coordinator</p>
                <TaskLine
                  title={titleOf(session)}
                  word={wordNow(session)}
                  before="Started"
                  onclick={() => workspace.openTask(session)}
                />
              </li>
            {:else if entry.kind === "handed"}
              <!-- An ask the group's or Home's Coordinator handed here (ADR 0038): the person's, in its words. -->
              <li class="said" data-entry={entry.id} data-copy-message={entry.id} tabindex="-1" data-testid="coordinator-handed" in:rise>
                <p class="from" data-copy-skip>From the {entry.name} Coordinator</p>
                <AgentText text={entry.text} onlink={openLink} />
              </li>
            {:else if entry.kind === "handed_to"}
              <li class="said" data-entry={entry.id} tabindex="-1">
                <p class="who" data-copy-skip>Coordinator</p>
                <p>{@render mark("send", "Handed on")}{entry.text}</p>
              </li>
            {:else if entry.kind === "forwarded"}
              {@const session = entry.session}
              <li class="said" data-entry={entry.id} tabindex="-1">
                <p class="who" data-copy-skip>Coordinator</p>
                <p>{@render mark("send", "Passed on to")}{@render name(session)}</p>
              </li>
            {:else if entry.kind === "closed"}
              <li class="said" data-entry={entry.id} tabindex="-1" data-testid="coordinator-closed" in:rise>
                <p class="who" data-copy-skip>Coordinator</p>
                {#each entry.sessions as session (session)}
                  <p>{@render mark(entry.archived ? "clock" : "stop", entry.archived ? "Archived" : "Stopped")}{@render name(session)}</p>
                {/each}
              </li>
            {:else if entry.kind === "answered"}
              <li class="said" data-entry={entry.id} tabindex="-1" data-testid="coordinator-answered" in:rise>
                <p class="who" data-copy-skip>Coordinator</p>
                {#each entry.answers ?? [] as sent, i (i)}
                  <p>{@render mark("reply", "Answered")}{@render name(sent.session)}: {sent.question} <b>{sent.answer}</b></p>
                {/each}
                {#each entry.left ?? [] as miss, i (i)}
                  <p class="said-text">{@render mark("person", "Left for you:")}{miss.question} {miss.answer}</p>
                {/each}
              </li>
            {:else if entry.kind === "decided"}
              {@const session = entry.session}
              <li class="said" data-entry={entry.id} tabindex="-1" data-testid="coordinator-decided" in:rise>
                <p class="who" data-copy-skip>Coordinator</p>
                <p>
                  {@render mark("rules", "Answered by your rule")}{@render name(session)}: {entry.question}
                  <b>{entry.answer}</b>
                </p>
                <p class="said-text">
                  "{entry.rule}"
                  <button type="button" class="name" onclick={() => workspace.openTask(session)}>Change</button>
                </p>
              </li>
            {:else if entry.kind === "resumed"}
              {@const went = entry.sessions ?? []}
              {@const left = entry.not_resumed ?? []}
              <li class="said" data-entry={entry.id} tabindex="-1" data-testid="coordinator-resumed" in:rise>
                <p class="who" data-copy-skip>Coordinator</p>
                {#if went.length === 1 && went[0]}
                  {@const session = went[0]}
                  <TaskLine
                    title={titleOf(session)}
                    word={wordNow(session)}
                    before="Continued"
                    onclick={() => workspace.openTask(session)}
                  />
                {:else if went.length > 1}
                  <ul class="lines">
                    {#each went as session (session)}
                      <li>
                        <TaskLine
                          title={titleOf(session)}
                          word={wordNow(session)}
                          before="Continued"
                          onclick={() => workspace.openTask(session)}
                        />
                      </li>
                    {/each}
                  </ul>
                {/if}
                {#each left as miss (miss.session)}
                  <p class="said-text">
                    {@render mark("warning", "Could not continue")}{@render name(miss.session)}: {miss.reason}
                  </p>
                {/each}
              </li>
            {:else if entry.kind === "proposed"}
              <!-- Asked where it was proposed, with Start and Not now, until one of them is pressed. -->
              {@const proposal = proposals.find((p) => p.reply_to === entry.reply_to)}
              {#if proposal}
                <li class="waits" data-entry={entry.id} data-waits data-mark="waits" data-testid="coordinator-waits">
                  <Proposal
                    {project}
                    text={proposal.text}
                    onstart={() => void start(proposal.reply_to)}
                    onnotnow={() => void notNow(proposal.reply_to)}
                  />
                </li>
              {/if}
            {:else if entry.kind === "report"}
              <!-- Under the Coordinator's words that follow it, when it said something of them. -->
              {#if !footed.has(entry.id)}{@render report(entry, false)}{/if}
            {:else if entry.message === NOT_NOW}
              {@const begun = entries.some((e) => e.kind === "started" && e.reply_to === entry.reply_to)}
              <!-- The person said not now: only the way back, until it is started after all. -->
              {#if !begun}
                <li class="said line" data-entry={entry.id} tabindex="-1" data-testid="coordinator-not-now">
                  <p class="who" data-copy-skip>Coordinator</p>
                  <p><button type="button" class="btn quiet sm" onclick={() => void start(entry.reply_to)}>Start</button></p>
                </li>
              {/if}
            {:else}
              <li class="said" data-entry={entry.id} tabindex="-1" data-mark="error" data-testid="coordinator-not-started">
                <p class="who" data-copy-skip>Coordinator</p>
                <p>{@render mark("error", "Could not start it:", true)}{entry.message}</p>
              </li>
            {/if}
            {@const ran = runs.filter((r) => r.after_seq === entry.id)}
            {#if ran.length > 0}<li class="ran"><CommandRuns runs={ran} agent="the Coordinator" /></li>{/if}
            {@render quietAt(entry.id)}
            {@render waitsAt(entry.id)}
          {/each}
          {#if away && (awayBefore === null || !entries.some((e) => e.id === awayBefore))}{@render awayBlock()}{/if}
          {#if lastRuns.length > 0}<li class="ran"><CommandRuns runs={lastRuns} agent="the Coordinator" /></li>{/if}
          {#if thinking}
            <!-- Not read out: the answer that follows is (one action, one announcement). Its Stop is in the box. -->
            <li class="said" data-testid="coordinator-thinking" in:rise={{ y: 0 }}>
              <p class="who" data-copy-skip aria-hidden="true">Coordinator</p>
              <div aria-hidden="true">
                {#if streaming?.text}<AgentText text={streaming.text} streaming onlink={openLink} />{/if}
                <!-- Always under its words: it reads and runs between messages, and the last words stay up meanwhile. -->
                <div class="turn" data-testid="coordinator-turn">
                  <Pulse word={turnLine(streaming)} since={thinkingSince} />
                </div>
              </div>
            </li>
          {/if}
        </ol>
        {#if offersPlan && !thinking}<div class="offer-at">
            <PlanOffer project={project.id} />
          </div>{/if}
      </div>
      <ScrollMarks {scroller} content={talk} fixed onjump={() => follower?.stop()} />
    {/snippet}
    <!-- No announce on a start: the conversation is a log and reads its Started line itself (A11Y-3). -->
    {#snippet dock()}<div class="on-box">{@render waitLine()}<Box bind:this={field} {project} id="coordinator-dock" answering={thinking} onstop={stopAnswer} /></div>{/snippet}
  </Centre>
  <ReplyPoint root={talk} onreply={replyTo} />
{/if}

<!-- A task named in a line: its title opens it, no button of its own beside every line. Words of the
     line, not a control: a selection takes them as it takes the rest (a <button> is a box apart in WebKit). -->
{#snippet name(session: string)}<span
    role="button"
    tabindex="0"
    class="name"
    onclick={() => workspace.openTask(session)}
    onkeydown={(event) => {
      if (event.code !== "Enter" && event.code !== "Space") return;
      event.preventDefault();
      workspace.openTask(session);
    }}>{titleOf(session)}</span
  >{/snippet}

<!-- What came of the tasks a report names: a line per task under the Coordinator's words. The title opens the task's own
     conversation at its report, where the lead's whole report reads (owner, 2026-12-09): not again here. -->
{#snippet report(entry: CoordinatorEntry & { kind: "report" }, foot: boolean)}
  {@const items = reportRows.get(entry.id)}
  {#if items}
  {@const view = reportView(items, entry.working ?? [], titleOf)}
  {@const above = foot ? undefined : beside.get(entry.id)}
  {@const under = foot || (view.working.length === 0 && view.rows.every((r) => above?.has(r.item.session)))}
  <li class="said" class:line={under} data-entry={entry.id} tabindex="-1" data-testid="coordinator-report">
    <p class="who" data-copy-skip>Coordinator</p>
    <ul class="lines">
      {#each view.rows as row (row.item.task)}
        {@const auto = keptForYou(row.item.task)}
        <li>
          {#if !above?.has(row.item.session)}<TaskLine
              title={titleOf(row.item.session)}
              word={wordNow(row.item.session, row.key)}
              onclick={() => workspace.openTask(row.item.session, entry.at_ms)}
            />{/if}
          <!-- Kept by itself: its line's glyph says so, and Undo stays within reach. No sentence of Ovra's own. -->
          {#if auto.length > 0 && auto.every((i) => i.can_undo_keep)}
            <p class="said-text" data-testid="report-decided">
              {@render mark("check", "Kept, its check passed")}<button
                type="button"
                class="name"
                onclick={() => void undoKept(auto)}>Undo</button
              >
            </p>
          {/if}
        </li>
      {/each}
    </ul>
    {#if view.working.length > 0}
      <!-- What still works, as its lines with their live glyphs: no sentence of Ovra's own. -->
      <ul class="lines" data-testid="report-working">
        {#each view.working as session (session)}
          <li>
            <TaskLine
              title={titleOf(session)}
              word={wordNow(session)}
              before="Still working:"
              onclick={() => workspace.openTask(session)}
            />
          </li>
        {/each}
      </ul>
    {/if}
  </li>
  {/if}
{/snippet}

<!-- What finished while the person was away, where they left: what the Coordinator said of it follows, in place. -->
{#snippet awayBlock()}
  {#if awayDone.length > 0}
    <li class="said" data-testid="coordinator-away-line" in:rise>
      <p class="who" data-copy-skip>Coordinator</p>
      <p class="said-text away">While you were away · {away?.words}</p>
      <ul class="lines" data-testid="coordinator-away">
        {#each awayDone as item (item.session)}
          {@const line = awayLine(item)}
          {@const word = wordNow(item.session, itemWord(item))}
          <li>
            <!-- Its state in words: the block is read once, after a break, so it says what came of each task. -->
            <TaskLine
              title={titleOf(item.session)}
              {word}
              label={word ? WORD[word] : null}
              onclick={() => workspace.openTask(item.session)}
            />
            {#if line}<p class="said-text">{line}</p>{/if}
          </li>
        {/each}
      </ul>
      {#if awayStep}
        <button type="button" class="btn sm away-next" data-testid="coordinator-away-next" onclick={awayGo}>{awayStep.label}</button>
      {/if}
    </li>
  {/if}
{/snippet}

<!-- A small mark in place of a sentence of Ovra's own: the icon shows what the line is, its tooltip and a
     screen reader have the words (owner, 2026-12-07: fixed sentences break the conversation's language). -->
{#snippet mark(icon: IconName, label: string, bad = false)}<span class="mark" class:bad title={label.replace(/:$/, "")}
    ><Icon name={icon} small /></span
  ><span class="visually-hidden">{`${label} `}</span>{/snippet}

<!-- What the person or Ovra decided right after line `id`: quiet lines in the conversation's order. -->
{#snippet quietAt(id: number)}
  {@const here = quiet.get(id)}
  {#if here && project}
    <li class="quiet" data-testid="coordinator-quiet">
      {#each here.settled as lead (lead)}
        <WaitRow {lead} wait={null} said={answered.get(lead) ?? null} title={titleOf(lead)} onsaid={() => {}} onopen={() => {}} />
      {/each}
      {#if here.decided.length > 0}<Decided rows={here.decided} onseen={(keys) => keys.forEach((k) => seen.add(k))} />{/if}
      {#if here.answered.length > 0}
        <Answered rows={here.answered} project={project.id} onseen={(keys) => keys.forEach((k) => seen.add(k))} />
      {/if}
    </li>
  {/if}
{/snippet}

<!-- What waits for the person, where it began to wait: a card in the conversation, never on the box, so a long
     question never covers what was said (owner, 2026-12-09, variant A). -->
{#snippet waitsAt(id: number)}
  {@const here = placed.get(id)}
  {#if here && project}
    <li class="waits" data-waits data-mark="waits" data-testid="coordinator-waits">
      {#each here.rows as row (row.lead)}
        <WaitRow
          lead={row.lead}
          wait={row.wait}
          said={answered.get(row.lead) ?? null}
          title={titleOf(row.lead)}
          atOnce
          onsaid={(done) =>
            answered.set(row.lead, { ...done, key: row.wait?.need.key ?? "", after: anchorAt.get(row.lead) ?? entries.at(-1)?.id ?? 0 })}
          onopen={(open) => (open ? opened.add(row.lead) : opened.delete(row.lead))}
        />
      {/each}
      {#if here.asked.length > 0}<Questions
          list={here.asked}
          title={titleOf}
          project={project.id}
          word={(lead) => wordNow(lead)}
          footed={linedAt(id)}
          onopen={(lead, since) => workspace.openTask(lead, since ?? undefined)}
          onsent={focusNext}
        />{/if}
    </li>
  {/if}
{/snippet}

<!-- One slim line over the box while what waits is out of sight: a press brings it into view. -->
{#snippet waitLine()}
  {#if waitingCount > 0 && hidden !== null}
    <p class="wait-line">
      <button type="button" class="wait-pill" data-testid="coordinator-wait-line" onclick={showWaiting}
        ><span class="dot" aria-hidden="true"></span>{waitingCount} waiting<Icon
          name={hidden === "up" ? "send" : "download"}
          small
        /></button
      >
    </p>
  {/if}
{/snippet}

<style>
  /* The step it runs, under the words it wrote so far. */
  .turn:not(:first-child) {
    margin-top: var(--sp-2);
  }
  /* What waits, in the conversation's column: a calm card with a hairline edge, as the decision cards in
     Claude's own chat, the same in a task (owner picked E, 2026-12-10); never a warm fill. */
  .talk > .waits {
    /* The answer fields' pill layers (ContextInput) are placed in it, so they scroll with it. */
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
    padding: var(--sp-4) var(--sp-5);
    border: 1px solid var(--separator);
    border-radius: var(--r-xl);
  }
  .on-box {
    position: relative;
    display: flex;
    flex-direction: column;
  }
  /* Over the box, never taking its room: it lies over the conversation's end. */
  .wait-line {
    position: absolute;
    bottom: calc(100% + var(--sp-2));
    left: 50%;
    z-index: 2;
    margin: 0;
    transform: translateX(-50%);
  }
  .wait-pill {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-2);
    height: var(--ctl-sm, 28px);
    padding: 0 var(--sp-3);
    color: var(--text);
    font: var(--t-small);
    white-space: nowrap;
    background: var(--menu);
    border: 0;
    border-radius: 999px;
    box-shadow: var(--card-shadow);
    cursor: pointer;
  }
  .wait-pill:hover {
    background: var(--s3);
  }
  .wait-pill .dot {
    width: 8px;
    height: 8px;
    background: var(--waits-fill);
    border-radius: 50%;
  }
  /* What was decided, where it happened: close under the line before it, quieter than the talk. */
  .talk > .quiet {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin-top: calc(var(--sp-2) - var(--sp-5));
    font: var(--t-small);
  }
  .more {
    position: relative;
    display: inline-flex;
  }
  .save-place {
    position: absolute;
    top: 100%;
    right: 0;
    z-index: 3;
    width: min(360px, 80vw);
    margin-top: var(--sp-1);
  }
  .more-note {
    position: absolute;
    top: 100%;
    right: 0;
    font: var(--t-small);
    color: var(--text-2);
    white-space: nowrap;
  }
  .more-note.error {
    color: var(--danger);
  }
  /* The find bar stays at the column's top right while the conversation scrolls under it. */
  .find-place {
    position: sticky;
    top: 0;
    z-index: 2;
    flex: none;
    height: 0;
  }
  .find-bar {
    position: absolute;
    top: var(--sp-2);
    right: var(--centre-inset);
  }
  /* In the conversation's column, as its lines are. */
  .notes {
    padding-inline: var(--centre-inset);
  }
  .trust:empty {
    display: none;
  }
  /* The plan offer keeps to the conversation's column, under its last line. */
  .offer-at {
    padding: 0 var(--centre-inset) var(--sp-5);
  }
  /* Lines stand a line's room apart, as in Claude's own app; that room holds an answer's toolbar
     half above it and its time under it (owner, 2026-12-08). */
  .talk {
    padding-inline: var(--centre-inset);
    display: flex;
    flex-direction: column;
    gap: var(--sp-6);
    margin-block: 0;
    padding-block: var(--sp-5);
    list-style: none;
  }
  /* No content-visibility on the lines: a line skipped out of sight stands at a guessed height and
     grows as it scrolls in, so the text jumps (WebKit has no scroll anchoring), and WebKit repaints
     more while lines come in and out of skipping (docs/design/scrolling.md). */
  /* The page's own lines are about the work (Started, Applied, Remembered, Stopped): small and grey. The
     Coordinator's words and the person's are the talk, larger (owner picked E, 2026-12-10). */
  .talk p {
    margin: 0;
    font: var(--t-line);
    color: var(--text-2);
  }
  .talk > :is([data-testid="coordinator-reply"], [data-testid="coordinator-handed"]),
  .talk p[data-testid="coordinator-greeting"] {
    font: var(--t-talk);
    color: var(--text);
  }
  .talk .lines {
    font: var(--t-line);
    color: var(--text-2);
  }
  /* The answer's toolbar (MessageBar) is drawn over it. */
  li:has(> :global(.bar)) {
    position: relative;
  }
  /* An answer right after another line of the Coordinator's: a hairline in the gap between them, so
     two answers never read as one (owner, 2026-12-08). The person's line or "New" between them already
     tells them apart. */
  .said + .said[data-testid="coordinator-reply"]::before {
    content: "";
    position: absolute;
    top: calc(var(--ctl-sm) / 2 - var(--sp-5));
    inset-inline: 0;
    height: 1px;
    background: var(--separator);
  }
  /* On its own page every line that is not the person's is the Coordinator's: its name is only read out. */
  .said > .who {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
    -webkit-user-select: none;
    user-select: none;
  }
  .you {
    position: relative;
    align-self: flex-end;
    max-width: 85%;
    padding: var(--sp-3) var(--sp-5);
    white-space: pre-wrap;
    font: var(--t-talk);
    /* Your words in a calm green bubble, the one look of everything the person says (owner picked E, 2026-12-10). */
    background: var(--bubble);
    border-radius: var(--r-bubble);
  }
  .from {
    margin: 0;
    color: var(--text-2);
    font-size: 12px;
  }
  .you.editing {
    width: 85%;
  }
  /* The Coordinator's reactions to the person's line, right under it. */
  .reacted {
    align-self: flex-end;
    margin-top: calc(-1 * var(--sp-2)) !important;
  }
  .earlier {
    align-self: center;
  }
  .fresh-row {
    display: flex;
    gap: var(--btn-gap);
    margin-top: var(--sp-2) !important;
  }
  /* Where the person started over, once the earlier lines show: a hairline with its name. */
  .divider {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    color: var(--text-2);
  }
  .divider::before,
  .divider::after {
    content: "";
    flex: 1;
    height: 1px;
    background: var(--s3);
  }
  .divider p {
    font: var(--t-caption) !important;
  }
  [tabindex="-1"]:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: var(--sp-1);
  }
  /* Tasks hang under the line that names them, close to it and to each other. */
  .lines {
    display: flex;
    flex-direction: column;
    gap: 0;
    margin: var(--sp-1) 0 0;
    padding: 0;
    list-style: none;
  }
  .talk > .line {
    margin-top: calc(var(--sp-1) - var(--sp-5));
  }
  /* A line hung under an answer takes the room its time had: the time goes to the right end. */
  .said:has(+ .line) > :global(.sent-at) {
    left: auto;
    right: 0;
  }
  .mark {
    display: inline-flex;
    margin-right: var(--sp-2);
    color: var(--text-3);
    vertical-align: -2px;
  }
  .mark.bad {
    color: var(--danger);
  }
  .then {
    margin-left: var(--sp-3);
  }
  .name {
    padding: 0;
    color: inherit;
    font: inherit;
    font-weight: 600;
    text-align: start;
    background: none;
    border: 0;
    cursor: pointer;
  }
  .name:hover {
    text-decoration: underline;
  }
  .name:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
    border-radius: var(--r-xs);
  }
  .next {
    display: flex;
    flex-wrap: wrap;
    gap: var(--btn-gap);
  }
  .remembered.gone {
    text-decoration: line-through;
  }
  .said-text {
    margin-top: var(--sp-1) !important;
  }
  .away {
    color: var(--text-3);
    font-size: var(--fs-ui-sm);
  }
  .away-next {
    margin-top: var(--sp-2);
  }
</style>
