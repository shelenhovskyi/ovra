<script lang="ts">
// One session's messages. Focusable so the keyboard can scroll it. Screen
// readers hear only what Claude says (a separate live region), not every
// tool output. What the person wrote, what Claude says and errors stay in
// full; each tool call is a one-line step that opens for its details, and
// reads and searches in a row fold into one group (`steps.ts`). It follows
// new messages until the person moves up, and again once they are back at the end.
import { type Snippet, tick, untrack } from "svelte";
import { SvelteSet } from "svelte/reactivity";
import { describeTool } from "../approvals/describe";
import { SKIPPED } from "../board/boards.svelte";
import { flashPassage } from "../kit/flash";
import { type FollowEnd, followEnd } from "../kit/follow-end";
import { afterEachFrame } from "../kit/frames";
import NewLine from "../kit/NewLine.svelte";
import { plainError } from "../kit/plain-error";
import ScrollMarks from "../kit/ScrollMarks.svelte";
import { aheadText } from "../kit/time";
import type { AgentMessage, AgentStatus, FilePart, MessageFrom, Reaction, Stuck, ToolCall } from "../lib/protocol";
import { askLines } from "../needs/ask";
import Icon from "../shell/Icon.svelte";
import { type Peek, peeking } from "../viewers/peek.svelte";
import AgentText from "./AgentText.svelte";
import { briefOf } from "./brief";
import { turnsOf } from "./checkpoints";
import { conversationCopy } from "./copy-menu";
import EditSent from "./EditSent.svelte";
import { isAuthFailure, isInterrupt, withoutEchoes } from "./errors";
import LiveActivity from "./LiveActivity.svelte";
import { linkTo } from "./links";
import MessageBar from "./MessageBar.svelte";
import { plainChat } from "./markdown";
import { compactedText } from "./passport";
import { findQuoted, outOfContext, quotedAnswers, showQuoted } from "./quote";
import Reactions from "./Reactions.svelte";
import ReplyPoint from "./ReplyPoint.svelte";
import { editedMessages } from "./reactions";
import SentAt from "./SentAt.svelte";
import SentText from "./SentText.svelte";
import { cardAnswersOnly } from "./sections";
import { allSeen, type Seen, seenIn, seenKey, shotName, shownIn } from "./seen";
import { SpokenQueue } from "./spoken-queue.svelte";
import { isBusy } from "./status";
import {
  type Burst,
  burstLine,
  entries,
  foldLabel,
  foldMeta,
  inFolder,
  isDenied,
  bursts as joinBursts,
  keepSame,
  type Note,
  noteLine,
  notesLabel,
  ownWords,
  type Run,
  type Step,
  shotsLabel,
  stepIcon,
  stepLabel,
  stepMeta,
  stepRuns,
  stepsIn,
  verbAndObject,
} from "./steps";
import { ideResult, shotIds, spawnedAgent } from "./tool-results";

/**
 * `agent`: the provider's display name, such as `Claude`, for the speaker label.
 * `workerName`: a task's worker by its session id, and `partTitle` by the
 * id Ovra's notes call it, so tool lines and notes name workers as the
 * person knows them (their titles).
 * `status` and `partial` (the text Claude is writing) show at the end what
 * a working session does now. `onretry`, when given, puts Retry on an error
 * that ended the last turn. `root`: the session's folder; files in it show
 * relative to it. `denied` tells a step the person denied from one that
 * failed, whatever the agent was told. `ongoback`, when given, puts "Go
 * back to here" in the bar of the person's message of each turn in
 * `checkpoints`, and `onsendfrom` "Send from here" in the edit of an earlier
 * one (`docs/specs/rewind.md`). `undone`: the turns a go-back undid, folded
 * into one line that opens them greyed, with `onundo`'s Undo.
 * `onlink`: a link the person clicked in what the agent said.
 * `tail`: what follows the last answer, such as its items to start as tasks.
 * `waits`: what waits for the person (a task's question cards), drawn where it began to wait (`waitsSince`, ms):
 *   before the first message after then, else after the last entry; the person's later lines go under it
 *   (owner, 2026-12-09, variant A).
 * `onanswer`, `onstartitems`: what the last answer's report sections offer (Answer in reply,
 *   Start as tasks); `onsendanswers`: the answers written on the latest answer's Needs you cards that
 *   still wait. Left out, they offer nothing. An earlier answer's Needs you, and every one once
 *   `settled` (a part its lead stopped), folds read only: the agent asks again if it still needs it.
 *   `toLead` (a part with a lead): its Needs you went to the lead, so it folds quietly, still answerable.
 * `bursts`: every run of steps between two messages folds into one line (the task sheet).
 * `live`: what a working session does now shows at the end; the task sheet shows it above its composer instead.
 * `shot`: a screenshot the agent took, by its id, as a `data:` URL; given, each one shows under its step.
 * `video`: how a video the agent made is read to play it, by its path as the step names it; none where it
 *   cannot be read. Pictures and videos open over the conversation and page with ← and → through all of them.
 * `agentLine`: an agent this session started (`spawn_agent`), by its session id, drawn hung under the steps that
 *   started it, as the Coordinator hangs its tasks under its lines (owner, 2026-12-08); left out, none shows.
 * `onreply`: the person replies to a passage of what the agent said (quote.ts): Reply on each
 *   answer, on a list item under the pointer and over selected words; left out, none of them shows.
 *   `fuller`: the passage in full (a whole answer in its own Markdown) when a compacted or new-conversation
 *   line follows it, so the agent may no longer have it; else null.
 */
let {
  messages,
  agent = "Agent",
  root = null,
  workerName = () => undefined,
  partTitle = () => undefined,
  status = null,
  stuck = null,
  partial = "",
  onretry,
  denied: answeredNo = () => false,
  checkpoints = new Set<number>(),
  undone = null,
  ongoback,
  onsendfrom,
  onundo,
  onlink,
  tail,
  waits,
  waitsSince = null,
  onanswer,
  onsendanswers,
  onstartitems,
  settled = false,
  toLead = false,
  asksOnBoard = false,
  bursts = false,
  live = true,
  shot,
  video,
  onreply,
  asks = [],
  asked = () => null,
  askedAt = () => null,
  newFrom = null,
  reactionsOf = () => [],
  onreact,
  onedit,
  agentLine,
}: {
  messages: AgentMessage[];
  agent?: string;
  root?: string | null;
  workerName?: (session: string) => string | undefined;
  partTitle?: (name: string) => string | undefined;
  status?: AgentStatus | null;
  /** Why the working turn may be stuck (`SessionInfo.stuck`). */
  stuck?: Stuck | null;
  partial?: string;
  onretry?: () => void;
  /** Whether the person's own answer denied this call (known while this window watched it). */
  denied?: (use: { name: string; input: unknown }) => boolean;
  checkpoints?: ReadonlySet<number>;
  undone?: { from: number; to: number } | null;
  ongoback?: (turn: number, text: string) => void;
  onsendfrom?: (turn: number, text: string) => void;
  onundo?: () => void;
  onlink?: (href: string) => void;
  tail?: Snippet;
  waits?: Snippet;
  waitsSince?: number | null;
  onanswer?: () => void;
  /** Sends the answers written on an answer's Needs you cards, as the person's message. */
  onsendanswers?: (text: string) => void;
  onstartitems?: () => void;
  agentLine?: Snippet<[string]>;
  /** No Needs you of this conversation waits for the person any more. */
  settled?: boolean;
  /**
   * A part with a lead: its Needs you went to the lead, who settles it or asks the person as its own
   * question (ADR 0027), so it shows quietly as sent to the lead, still answerable.
   */
  toLead?: boolean;
  /**
   * The core put its Needs you on the task's board, whose cards ask it at the end of the conversation
   * (docs/specs/flow-state.md, D): its reports draw no Needs you cards of their own.
   */
  asksOnBoard?: boolean;
  bursts?: boolean;
  live?: boolean;
  shot?: (id: number) => Promise<string>;
  video?: (path: string) => ((offset: number) => Promise<FilePart>) | null;
  onreply?: (quote: string, fuller: string | null) => void;
  /** What the agent asked on Ovra's own cards, which its answers' Needs you does not repeat. */
  asks?: readonly string[];
  /** A board question's words by its id, for an answer whose question the conversation never held (a report's Needs you). */
  asked?: (id: string) => string | null;
  /** When a board question was asked (ms), by its id: its answer stands there, not where it was sent. */
  askedAt?: (id: string) => number | null;
  /** The first message the person had not seen when the conversation opened: a "New" line goes above it. */
  newFrom?: number | null;
  /** The reactions on a message (reactions.ts); shown under it. */
  reactionsOf?: (message: AgentMessage) => readonly Reaction[];
  /** The person reacts to the agent's message, or takes it back; left out, no React button. */
  onreact?: (message: AgentMessage, emoji: string, on: boolean) => void;
  /** The person changes the words of their own message (docs/specs/edit-message.md); left out, no Edit button. */
  onedit?: (message: AgentMessage, text: string) => Promise<void>;
} = $props();

/** The person's message being edited in place. */
let editing = $state.raw<AgentMessage | null>(null);

/** Who wrote what an agent was sent: never "You" for text the person did not write. */
const FROM: Record<MessageFrom, string> = {
  person: "You",
  coordinator: "Coordinator",
  ovra: "Ovra",
  unknown: "Sender not recorded",
};
const MAX_OUTPUT = 2000;
const MAX_SPOKEN = 300;
let box = $state<HTMLElement>();

/** A long output's start and its end, where errors and summaries are; the middle is left out. */
function clip(text: string): string {
  if (text.length <= MAX_OUTPUT) return text;
  const head = MAX_OUTPUT / 4;
  const tail = MAX_OUTPUT - head;
  return `${text.slice(0, head)}\n… ${text.length - MAX_OUTPUT} characters left out …\n${text.slice(-tail)}`;
}

/** A part named in Ovra's notes, by its title where it has one. */
const titled = (name: string): string => partTitle(name) ?? name;

/** A tool call in words, with a worker named for the person and files relative to the session's folder. */
function describe(tool: string, input: unknown, call: ToolCall | undefined) {
  return describeTool(tool, input, inFolder(call, root), workerName);
}

/** The file a step works on, in full, for its tooltip. */
function fileOf(step: Step): string | null {
  return step.use?.call?.paths?.[0] ?? null;
}

const baseName = (path: string) => path.slice(path.lastIndexOf("/") + 1);

/**
 * Whether a step's file is one "Open" can show: a plain path, relative to
 * the session's folder or absolute (outside it, the core refuses keys and
 * Ovra's own data), never an address.
 */
function canOpen(path: string): boolean {
  return !/[\\?#%]|^[a-z][a-z0-9+.-]*:/i.test(path) && !path.split("/").includes("..");
}

const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

/**
 * An open burst shows this many of its last runs (or all of them, when one
 * more would be the only one folded); the rest stay behind "N steps before".
 */
const LATEST = 4;

/**
 * A burst folded from its pinned line, far down its steps: its line comes
 * back into view where the burst begins, not off the top of the scroll.
 */
function keepLineInView(event: Event): void {
  const burst = event.currentTarget as HTMLDetailsElement;
  // Following the end, a burst folds itself as its turn ends: the end stays in view, not the line.
  if (burst.open || !box || follower?.following) return;
  const line = burst.querySelector("summary");
  if (!line) return;
  const above = line.getBoundingClientRect().top - box.getBoundingClientRect().top;
  if (above < 0) box.scrollTop += above;
}

/** Whether a video the agent named can play over the conversation. */
const plays = (path: string) => video !== undefined && canOpen(path) && video(path) !== null;

/** A picture or video the agent looked at, as the look shows it: nothing to open beside, it is no project file. */
function peekOf(item: Seen): Peek {
  if (item.kind === "video") {
    const parts = video?.(item.path) ?? null;
    return {
      path: item.path,
      line: null,
      read: () => Promise.reject(new Error("a video plays from its parts")),
      ...(parts ? { video: parts } : {}),
    };
  }
  return {
    path: item.name,
    line: null,
    read: async () => {
      const src = await (shot?.(item.id) ?? Promise.reject(new Error("no pictures here")));
      const base64 = src.slice(src.indexOf(",") + 1);
      return {
        path: item.name,
        size: Math.floor((base64.length * 3) / 4),
        mtime_ms: 0,
        body: { kind: "binary", mime: src.slice(5, src.indexOf(";")) || "image/png", base64 },
      };
    },
  };
}

/** Opens what the agent looked at over the conversation (Quick Look), at `item`, with ← and → to the rest. */
function lookAt(item: Seen): void {
  const at = media.findIndex((m) => seenKey(m) === seenKey(item));
  if (at < 0) peeking.show(peekOf(item));
  else peeking.showAll(media.map(peekOf), at);
}

/** The entries last shown: their rows need no update when a message comes. */
let previous: ReturnType<typeof entries> = [];
/**
 * A turn's end draws nothing: the next message already says the turn ended,
 * and a stopped or failed turn says so in its own row (owner, 2026-12-04:
 * a line between every two replies was noise).
 * Entries that did not change stay the same objects (`keepSame`).
 */
/** Kinds that mark a place in the conversation and show no line of their own (a go-back shows as its fold). */
const HIDDEN = new Set<AgentMessage["kind"]>(["started", "turn_end", "went_back", "went_back_undone"]);
const shown = $derived.by(() => {
  // Answers given on a report's Needs you cards show on those cards, not again as the person's message.
  const onCards = cardAnswersOnly(messages);
  const next = entries(
    // The passport shows under the task's Details, when the person turned it on.
    withoutEchoes(messages).filter((m) => !HIDDEN.has(m.kind) && !onCards.has(m)),
  );
  previous = keepSame(previous, next);
  return bursts ? joinBursts(previous) : previous;
});

/**
 * The pictures the agent showed the person on purpose (`show_image`), drawn
 * under the answer that follows their steps, with its captions, rather than
 * on the steps' line above it (owner, 2026-12-08): by the answer's index.
 */
const shownWith = $derived.by(() => {
  const out = new Map<number, (Seen & { kind: "shot"; caption: string })[]>();
  if (!shot) return out;
  shown.forEach((entry, i) => {
    if (entry.kind !== "burst" && entry.kind !== "steps") return;
    const next = shown[i + 1];
    if (next?.kind !== "message" || next.message.kind !== "assistant_text" || next.message.parent) return;
    const pictures = shownIn(entry.steps);
    if (pictures.length > 0) out.set(i + 1, pictures);
  });
  return out;
});

/** Every picture and video the agent looked at in this conversation, in order, each once: what ← and → page through. */
const media = $derived(
  allSeen(shown.flatMap((e) => (e.kind === "burst" || e.kind === "steps" ? e.steps : []))).filter((item) =>
    item.kind === "shot" ? shot !== undefined : plays(item.path),
  ),
);

/**
 * A long conversation opens with its last entries drawn; older ones come as
 * the person scrolls up, or presses "Show earlier messages". Drawing every
 * entry of a 300-message task took about 100 ms each time it opened.
 */
const FIRST = 60;
const MORE = 60;
/**
 * It opens with its last `SOON` entries, about a screen, and draws the rest of its `FIRST`
 * `SOON` at a time after each frame: drawing 60 rich entries before the first frame took
 * 80-150 ms of each switch to it (tests/e2e/ux/switch.ts).
 */
const SOON = 15;
/** The conversation's first message: a new one is another conversation (or the same one read again). */
const head = $derived(messages[0]);
/** How many entries there were when this conversation was first drawn: new ones join below. */
const base = $derived.by(() => {
  void head;
  return untrack(() => shown.length);
});
/** The older entries the person asked for, in this conversation. */
let older = $state.raw<{ head: AgentMessage | undefined; count: number }>({ head: undefined, count: 0 });
/**
 * Where the drawn entries start once the oldest went, in this conversation: while the person
 * follows the end, entries over `FIRST + MORE` go from the top, so a task that runs for hours
 * costs as little per new message as a fresh one.
 */
let trim = $state.raw<{ head: AgentMessage | undefined; at: number }>({ head: undefined, at: 0 });
const start = $derived(Math.max(base, trim.head === head ? trim.at : 0));
/** How many of its last entries this conversation draws so far, up to `FIRST`: `SOON` as it opens. */
let warmed = $state.raw<{ head: AgentMessage | undefined | null; count: number }>({ head: null, count: SOON });
const first = $derived(warmed.head === head ? warmed.count : SOON);
const from = $derived(
  Math.min(Math.max(0, start - first - (older.head === head ? older.count : 0)), Math.max(0, shown.length - first)),
);
const drawn = $derived(from > 0 ? shown.slice(from) : shown);
/** The entry what waits goes before: the first message after it began to wait; -1 after them all. */
const waitsAt = $derived.by(() => {
  if (!waits) return -1;
  if (waitsSince === null) return -1;
  const at = shown.findIndex(
    (e) =>
      e.kind === "message" &&
      (e.message.kind === "user_text" || e.message.kind === "assistant_text") &&
      (e.message.at_ms ?? 0) > waitsSince,
  );
  return at < 0 ? -1 : Math.max(at, from);
});
/**
 * Answers given on a question's card stand where the card stood, not at the end where they were sent, with
 * other lines between them and the question (owner, 2026-12-10): `homes` holds them by the entry they go
 * before, `moved` the ones taken from their own place, and `hooks` the lead's next message after each one
 * moved, which opens with a line naming the question it answers.
 */
const placed = $derived.by(() => {
  const homes = new Map<number, number[]>();
  const moved = new Set<number>();
  const hooks = new Map<number, number>();
  shown.forEach((entry, i) => {
    if (entry.kind !== "answer" || !entry.of) return;
    const asked = askedAt(entry.of);
    if (asked === null) return;
    const home = shown.findIndex(
      (e, j) =>
        j < i &&
        e.kind === "message" &&
        (e.message.kind === "user_text" || e.message.kind === "assistant_text") &&
        (e.message.at_ms ?? 0) > asked,
    );
    if (home < 0 || home < from) return;
    homes.set(home, [...(homes.get(home) ?? []), i]);
    moved.add(i);
    const next = shown.findIndex(
      (e, k) => k > i && e.kind === "message" && e.message.kind === "assistant_text" && !e.message.parent,
    );
    if (next >= 0 && !hooks.has(next)) hooks.set(next, i);
  });
  return { homes, moved, hooks };
});

/** Brings the answer at entry `at` into view with a flash: the line over the lead's reply names it. */
function showAnswer(at: number): void {
  const el = box?.querySelector<HTMLElement>(`[data-answer="${at}"]`);
  if (!el) return;
  follower?.stop();
  el.scrollIntoView({ block: "center" });
  flashPassage(el);
}
/** The Markdown the message at `key` (its index in `shown`) was written in, for Copy as Markdown. */
function sourceOf(key: string): string | null {
  const entry = shown[Number(key)];
  return entry?.kind === "message" && "text" in entry.message ? entry.message.text : null;
}

/** The items Ovra sent with the person's message at `i`: its context note, just after it. */
function contextNote(i: number): string | undefined {
  const next = shown[i + 1];
  if (next?.kind !== "notes") return undefined;
  return next.notes.find((note) => note.line === "Context sent")?.rest;
}

/** Draws every older entry, for find in the conversation (`find.svelte.ts`). */
export async function showAll(): Promise<void> {
  if (from === 0) return;
  older = { head, count: shown.length };
  await tick();
}

/** The element that holds the conversation's text, for find. */
export function textRoot(): HTMLElement | null {
  return box ?? null;
}

/** Shows the passage a sent reply quoted, drawing older entries when it is not drawn yet. */
async function showQuote(quote: string, sentAt: HTMLElement): Promise<void> {
  if (!box) return;
  let found = findQuoted(box, quote, sentAt);
  if (!found && from > 0) {
    await showAll();
    found = findQuoted(box, quote, sentAt);
  }
  if (!found) return;
  follower?.stop();
  showQuoted(found);
}

/**
 * Shows message `index` (in `messages`) at the top of the log, drawing older entries when it is not drawn yet, with
 * the flash a quoted passage gets: a report the Coordinator retold opens here (owner, 2026-12-09). False when no
 * entry shows that message.
 */
export async function showMessage(index: number): Promise<boolean> {
  const message = messages[index];
  const at = shown.findIndex((entry) => entry.kind === "message" && entry.message === message);
  if (!message || at < 0) return false;
  if (at < from) await showAll();
  await tick();
  const el = box?.querySelector<HTMLElement>(`[data-copy-message="${at}"]`);
  if (!el) return false;
  follower?.stop();
  el.scrollIntoView({ block: "start" });
  flashPassage(el);
  return true;
}

/** Draws more entries above, and keeps what the person reads where it was. */
function drawAbove(draw: () => void): void {
  const before = box ? { top: box.scrollTop, height: box.scrollHeight } : null;
  draw();
  void tick().then(() => {
    if (!box || !before) return;
    // Chromium keeps the reading in place on its own (scroll anchoring); WebKit does not.
    if (Math.abs(box.scrollTop - before.top) < 1) box.scrollTop = before.top + box.scrollHeight - before.height;
  });
}

/** Draws `MORE` older entries above. */
function showEarlier(): void {
  if (from === 0) return;
  drawAbove(() => {
    warmed = { head, count: FIRST };
    older = { head, count: (older.head === head ? older.count : 0) + MORE };
  });
}

// A conversation drawn with its last `SOON` entries draws the rest of its first `FIRST`, `SOON`
// more after each frame; all at once when those do not fill the log.
$effect(() => {
  const conversation = head;
  const log = box;
  if (!log || untrack(() => warmed.head) === conversation) return;
  if (untrack(() => from) === 0 || log.scrollHeight <= log.clientHeight) {
    warmed = { head: conversation, count: FIRST };
    return;
  }
  warmed = { head: conversation, count: SOON };
  return afterEachFrame(() => {
    if (warmed.head !== conversation || warmed.count >= FIRST || from === 0) return false;
    drawAbove(() => (warmed = { head: conversation, count: warmed.count + SOON }));
    return true;
  });
});

const turnOf = $derived(turnsOf(messages));
/** The agents a run of steps started, by session id, each once. */
function spawnedIn(steps: readonly Step[]): string[] {
  const ids = steps.flatMap((step) => {
    const id = step.result ? spawnedAgent(step.use?.name, step.result.output, step.result.is_error) : null;
    return id ? [id] : [];
  });
  return [...new Set(ids)];
}

/** While the agent works, the burst it is in stays open: its steps show as they happen. */
const openBurst = $derived(bursts && isBusy(status) && shown.at(-1)?.kind === "burst" ? shown.length - 1 : -1);
/** Each entry's turn, from 1; 0 before the first message. */
/** The message an entry starts with. */
function firstOf(entry: (typeof shown)[number]): AgentMessage | null | undefined {
  return entry.kind === "message"
    ? entry.message
    : entry.kind === "notes" || entry.kind === "answer" || entry.kind === "burst"
      ? entry.first
      : (entry.steps[0]?.use ?? entry.steps[0]?.result);
}
const turnAt = $derived(
  shown.map((entry) => {
    const key = firstOf(entry);
    return key ? (turnOf.get(key) ?? 0) : 0;
  }),
);
/**
 * The entry the "New" line goes above: the first that starts at or after message `newFrom`.
 * None once the person wrote after it: they read up to there.
 */
const newAt = $derived.by(() => {
  if (newFrom === null || newFrom >= messages.length) return -1;
  for (let m = newFrom; m < messages.length; m++) {
    const message = messages[m];
    if (message?.kind === "user_text" && message.from === "person") return -1;
  }
  const at = new Map(messages.map((m, i) => [m, i]));
  return shown.findIndex((entry) => {
    const key = firstOf(entry);
    return key != null && (at.get(key) ?? -1) >= newFrom;
  });
});
/** The person's first message in each turn: "Go back to here" sits on it. */
const opens = $derived.by(() => {
  const seen = new Set<number>();
  const out = new Set<AgentMessage>();
  for (const message of messages) {
    const turn = turnOf.get(message) ?? 0;
    if (message.kind !== "user_text" || message.from !== "person" || seen.has(turn)) continue;
    seen.add(turn);
    out.add(message);
  }
  return out;
});
/** The undone turns are shown, greyed, instead of their fold. */
let showUndone = $state(false);
/** How many messages the fold holds: the person's and the agent's words. */
const undoneCount = $derived(
  undone === null
    ? 0
    : messages.filter((m) => {
        const turn = turnOf.get(m) ?? 0;
        return (m.kind === "user_text" || m.kind === "assistant_text") && turn >= undone.from && turn <= undone.to;
      }).length,
);
/** The latest turn: an edit of an earlier message may go back and send from there. */
const lastTurn = $derived(Math.max(0, ...turnOf.values()));
/** Long messages the person opened to read whole. */
const opened = new SvelteSet<AgentMessage>();
const isUndone = (turn: number) => undone !== null && turn >= undone.from && turn <= undone.to;

function lines(text: string): string {
  const n = text.split("\n").length;
  return n === 1 ? "1 line" : `${n} lines`;
}

/** The last thing the agent said, for the live region. */
const lastSaid = $derived.by(() => {
  for (let i = messages.length - 1; i >= 0; i--) if (messages[i]?.kind === "assistant_text") return messages[i];
  return undefined;
});
/** Worked out again only when the agent says something new, not at each of its steps. */
const spoken = $derived.by(() => {
  if (lastSaid?.kind !== "assistant_text") return "";
  const text = plainChat(lastSaid.text);
  return `${agent}: ${text.length > MAX_SPOKEN ? `${text.slice(0, MAX_SPOKEN)}…` : text}`;
});

/** The live line: the agent's lines, read one at a time, never cutting each other short. */
const voice = new SpokenQueue(untrack(() => spoken));
$effect(() => {
  const line = spoken;
  untrack(() => voice.say(line));
});
$effect(() => () => voice.stop());

/** The person scrolled up to read: "Jump to latest" brings the view back. */
let detached = $state(false);
/** Scrolled down from the top: the top line fades out under what sits above, never cut through its letters. */
let faded = $state(false);
/** How many entries there were when the person scrolled away: the rest are new to them. */
let seen = $state(0);
const fresh = $derived(detached ? Math.max(0, shown.length - seen) : 0);

/** Room left above the "New" line when a conversation opens at it. */
const NEW_ROOM_PX = 16;
/** Closer than this to the top, the older entries are drawn. */
const EARLIER_PX = 400;

function onscroll(): void {
  if (!box) return;
  if (from > 0 && box.scrollTop < EARLIER_PX) showEarlier();
  faded = box.scrollTop > 0;
}

/** Follows the end until the person moves up, by any means; again once they are back at the end. */
let follower: FollowEnd | null = null;
$effect(() => {
  if (!box) return;
  const f = followEnd(box, (following) => {
    if (!following) seen = untrack(() => shown.length);
    detached = !following;
  });
  follower = f;
  return () => {
    f.destroy();
    if (follower === f) follower = null;
  };
});

// Older entries the person asked for stay, and so does all of it while they read up.
$effect(() => {
  const count = shown.length;
  if (detached || (older.head === head && older.count > 0) || count - from <= FIRST + MORE) return;
  trim = { head, at: count };
});

function jump(): void {
  if (!box) return;
  follower?.toEnd();
  // The button goes away: focus moves to the log it scrolled, not to the page.
  box.focus({ preventScroll: true });
}

// Follow new messages, and the text that streams in, unless scrolled away.
// The person's own message always brings the view down: they want to see the answer.
// Keyed by what changes the end, not by the status object: every activity
// of the agent brings a new one, and each follow costs a layout of the log.
const end = $derived(`${messages.length} ${partial.length} ${status?.state ?? ""}`);
/**
 * Where the person's latest message, already brought into view, stands: the text streaming in
 * after it is not theirs, and the same conversation read again is not a new message.
 */
let lastSent: { head: AgentMessage | undefined; at: number } = { head: undefined, at: -1 };
// Runs after the follower's effect above, which `bind:this` has given the log by then.
$effect(() => {
  void [end, tail, waits, waitsAt];
  const at = messages.length - 1;
  const last = messages[at];
  const sent = last?.kind === "user_text" && last.from === "person" && (lastSent.head !== head || lastSent.at !== at);
  if (sent) lastSent = { head, at };
  if (sent) follower?.toEnd();
  else follower?.keep();
});

// A card opening under the log makes it shorter without a scroll, and the log's lines can grow
// with no new message (a picture loading, steps folding, a question that waits at the end):
// keep the end in view.
// The list lays out as its lines (`display: contents`): each line is watched.
let entriesEl = $state<HTMLOListElement>();
$effect(() => {
  const list = entriesEl;
  if (!box || !list || typeof ResizeObserver === "undefined") return;
  const observer = new ResizeObserver(() => follower?.keep());
  observer.observe(box);
  const watched = new WeakSet<Element>();
  const watch = () => {
    for (const line of list.children) {
      if (watched.has(line)) continue;
      watched.add(line);
      observer.observe(line);
    }
  };
  watch();
  const added = new MutationObserver(watch);
  added.observe(list, { childList: true });
  return () => {
    added.disconnect();
    observer.disconnect();
  };
});

/**
 * The conversation this transcript last opened at its "New" line: it opens there, near the top,
 * once, and at its end when nothing is new.
 */
let placedFor: AgentMessage | undefined | null = null;
$effect(() => {
  const at = newAt;
  const conversation = head;
  if (!box || at < 0 || placedFor === conversation) return;
  placedFor = conversation;
  untrack(() => {
    if (at < from) warmed = { head: conversation, count: FIRST };
    if (at < from) older = { head: conversation, count: shown.length };
  });
  void tick().then(() => {
    const log = box;
    const line = log?.querySelector<HTMLElement>("[data-testid=new-divider]");
    if (!log || !line) return;
    const top = line.getBoundingClientRect().top - log.getBoundingClientRect().top + log.scrollTop - NEW_ROOM_PX;
    if (top + log.clientHeight >= log.scrollHeight - 1) return;
    follower?.stop();
    log.scrollTop = Math.max(0, top);
  });
});

/** The agent's last answer, after the person's last message: its report sections offer what to do next. */
const lastAnswer = $derived.by(() => {
  for (let n = messages.length - 1; n >= 0; n--) {
    const m = messages[n];
    if (!m || m.kind === "user_text") return null;
    if (m.kind === "assistant_text" && !m.parent) return m;
  }
  return null;
});

/** The agent's latest answer, even with the person's card answers after it: the one whose Needs you may still wait. */
const latestAnswer = $derived.by(() => {
  for (let n = messages.length - 1; n >= 0; n--) {
    const m = messages[n];
    if (m?.kind === "assistant_text" && !m.parent) return m;
  }
  return null;
});

/** Every passage the person's messages quoted, with what they said to it: Needs you cards show these as answered. */
/** A reply to `quote`; `whole` (the answer's own Markdown) goes too when the agent may no longer have it. */
function replyTo(quote: string, whole = quote): void {
  onreply?.(quote, box && outOfContext(box, quote) ? whole : null);
}

const answered = $derived(messages.flatMap((m) => (m.kind === "user_text" ? quotedAnswers(m.text) : [])));
/** The person's own words after each answer of the agent, up to its next one: they answer its Needs you cards in turn. */
const typedAfter = $derived.by(() => {
  const out = new Map<AgentMessage, string[]>();
  let from = -1;
  const close = (to: number) => {
    const answer = messages[from];
    if (answer) out.set(answer, ownWords(messages.slice(from + 1, to)));
  };
  messages.forEach((m, i) => {
    if (m.kind !== "assistant_text" || m.parent) return;
    close(i);
    from = i;
  });
  close(messages.length);
  return out;
});

/** The error that ended the last turn: it gets Retry (the turn's end after it is not shown). */
const lastError = $derived.by(() => {
  const entry = shown.at(-1);
  return entry?.kind === "message" && entry.message.kind === "error" && !isInterrupt(entry.message) ? entry : undefined;
});

/** Why the session failed, when its transcript does not end with that error itself. */
const failure = $derived(status?.state === "failed" && !lastError ? status.message : null);

/** Details that are literal text (commands, paths, edited strings): shown in mono, as in the request box. */
const LITERAL: ReadonlySet<string> = new Set([
  "command",
  "file",
  "path",
  "url",
  "pattern",
  "old string",
  "new string",
  "content",
  "Input",
]);
</script>

<!-- The person's answer on a question's card, where it shows: its own place, or where the card stood. -->
{#snippet answerCard(entry: Extract<(typeof shown)[number], { kind: "answer" }>, turn: number, at: number)}
  <!-- The person's answer is their words: the bubble everything they say has, whatever they answered with
       (a picked option, their own words, Skip), the question small over it (owner picked E, 2026-12-10). -->
  {@const question = entry.question ?? asked(entry.of)}
  {@const skipped = entry.text === SKIPPED}
  <li class="board-answer" class:skipped class:undone={isUndone(turn)} data-testid="board-answer" data-answer={at}>
    <span class="visually-hidden">{skipped ? "You skipped" : "You answered"}</span>
    {#if question}
      <!-- Its first sentence only: the whole question, options and all, is the card it was asked on. -->
      <p class="asked" title={question}>
        {entry.asker ? `${titled(entry.asker)}: ` : ""}{askLines({ text: question }).title}
      </p>
    {/if}
    {#if skipped}
      <p class="said" aria-hidden="true">Skipped</p>
    {:else if entry.picked.length > 1}
      <ul class="said several" aria-label="Picked">
        {#each entry.picked as option, i (i)}<li>{option}</li>{/each}
      </ul>
    {:else}
      <p class="said">{entry.text}</p>
    {/if}
  </li>
{/snippet}

{#snippet card(step: Step)}
  {@const sub = step.use?.parent || step.result?.parent ? "Subagent: " : ""}
  {@const failed = step.result?.is_error ?? false}
  {@const said = failed && step.use !== null && answeredNo(step.use)}
  {@const denied = isDenied(step, answeredNo)}
  {@const summary = step.use ? describe(step.use.name, step.use.input, step.use.call) : null}
  {@const plain = step.use && step.result && !failed ? ideResult(step.use.name, step.result.output, workerName) : null}
  {@const parts = verbAndObject(stepLabel(step, summary?.action ?? ""), summary?.object ?? "")}
  {@const meta = failed ? "" : stepMeta(step)}
  {@const file = fileOf(step)}
  <details class="step" class:failed={failed && !denied} class:sub={sub !== ""}>
    <summary title={file ?? step.use?.name}>
      <Icon name={stepIcon(step)} small />
      {#if denied && !summary}
        <span class="label">{sub}Not run: you denied it or interrupted the turn</span>
      {:else}
        <span class="label" class:verb={parts.object !== ""}>{sub}{parts.verb}</span>
        <!-- A file is cut from the left, so its name stays in sight. -->
        {#if parts.object}<code class="object" class:path={file !== null}
            ><bdi>{file?.startsWith("/") && parts.object === file ? baseName(file) : parts.object}</bdi></code
          >{/if}
      {/if}
      <!-- The person's own No is no failure; the CLI's words alone may also mean an interrupt. -->
      {#if denied && summary}<span class="flag quiet">{said ? "Denied" : "Not run"}</span>{/if}
      {#if failed && !denied}<span class="flag">failed</span>{/if}
      {#if meta}<span class="meta">{meta}</span>{/if}
    </summary>
    <div class="body">
      <!-- The file it wrote or read opens where its task shows files: from the task's copy, read-only, if it changed it. -->
      {#if file && onlink && !failed && !denied && canOpen(file)}
        <button type="button" class="btn sm open-file" onclick={() => onlink(file)}>Open {baseName(file)}</button>
      {/if}
      {#if summary}
        {#each summary.details as detail}
          <p class="detail" data-testid="tool-detail">
            <span class="label">{capital(detail.label)}:</span>
            {#if LITERAL.has(detail.label)}<code class="literal">{detail.text}</code>{:else}{detail.text}{/if}
          </p>
        {/each}
      {/if}
      {#if plain && step.result}
        <!-- Ovra's tool answered the agent in JSON with ids: the sentence, the raw answer folded. -->
        <p>{plain}</p>
        <details class="raw">
          <summary class="detail">What {agent} got</summary>
          <pre>{clip(step.result.output)}</pre>
        </details>
      {:else if step.result?.output && !denied}
        <p class="detail">Output, {lines(step.result.output)}:</p>
        <pre>{clip(step.result.output)}</pre>
      {/if}
    </div>
  </details>
  {@const kept = shot && step.use && step.result && !failed ? shotIds(step.use.name, step.result.output) : []}
  {#if shot}
    <!-- The core keeps the last few; an older one shows nothing. -->
    {#each kept as id (id)}
      {@const name = shotName(step)}
      <!-- A thumbnail among steps, a bounded picture alone; the whole picture opens over the conversation. -->
      {#await shot(id) then src}<button type="button" class="shot" title={name} onclick={() => lookAt({ kind: "shot", id, name })}
          ><img
            {src}
            alt={step.use?.name.startsWith("mcp__ovra__") ? `Screenshot ${agent} took` : `Picture ${agent} looked at`}
            data-testid="step-shot"
          /></button
        >{:catch}{/await}
    {/each}
  {/if}
{/snippet}

{#snippet runItem(run: Run)}
  {#if run.kind === "step"}{@render card(run.step)}{:else if run.kind === "shots"}
    <!-- "Command, then read its screenshot" again and again: one line, the steps inside. -->
    <details class="group shots" data-testid="shot-run">
      <summary>{shotsLabel(run.steps)}</summary>
      <div class="cards">{#each run.steps as step, m (m)}{@render card(step)}{/each}</div>
    </details>
  {:else}
    <!-- The same step again and again ("Swiped on the simulator 3 times"), or a row of commands: one line. -->
    {@const meta = foldMeta(run.steps)}
    <details class="group same" data-testid="same-run">
      <summary>{run.label}{#if meta}<span class="meta">{meta}</span>{/if}</summary>
      <div class="cards">{#each run.steps as step, m (m)}{@render card(step)}{/each}</div>
    </details>
  {/if}
{/snippet}

{#snippet notesCards(notes: Note[], lines: boolean)}
  {#each notes as { line, rest, files }, n (n)}
    {#if lines}<p>{noteLine(line, titled)}</p>{/if}
    {#if files}
      <pre class="files">{rest}</pre>
    {:else if rest}
      <p class="detail">Message sent to {agent}:</p>
      <pre>{clip(rest)}</pre>
    {/if}
  {/each}
{/snippet}

{#snippet burst(entry: Burst, turn: number, current: boolean, answered: boolean)}
  {@const meta = foldMeta(entry.steps)}
  <!-- One run alone ("Ran 4 commands") is what the burst's own line says: its steps, not that line again (owner, 2026-12-10). -->
  {@const all = stepRuns(entry.steps)}
  {@const lone = all.length === 1 && all[0] && all[0].kind !== "step" ? all[0] : null}
  {@const runs = lone ? lone.steps.map((step): Run => ({ kind: "step", step })) : all}
  {@const hide = runs.length > LATEST + 1 ? runs.length - LATEST : 0}
  {@const before = stepsIn(runs.slice(0, hide))}
  {@const beforeSeen = hide > 0 && shot ? seenIn(runs.slice(0, hide).flatMap((r) => (r.kind === "step" ? [r.step] : r.steps))).filter((i): i is Seen & { kind: "shot" } => i.kind === "shot") : []}
  <!-- What it showed the person on purpose goes under its answer, when one follows (shownWith). -->
  {@const seen = seenIn(entry.steps).filter((item) => (item.kind === "video" || shot) && !(answered && item.kind === "shot" && item.caption))}
  <li class="steps" class:undone={isUndone(turn)}>
    <details class="group burst" data-testid="burst" open={current} ontoggle={keepLineInView}>
      <summary
        ><span class="turn" aria-hidden="true"><Icon name="chevron-right" small /></span><span class="label"
          >{burstLine(entry, answeredNo, titled)}</span
        >{#if meta}<span class="meta">{meta}</span>{/if}</summary
      >
      <div class="cards">
        {#if hide > 0}
          <!-- Open, a burst shows its latest steps; what came before stays a fold away, its pictures in small (owner, 2026-12-08). -->
          <details class="group earlier-steps" data-testid="earlier-steps">
            <summary
              >{before === 1 ? "1 step before" : `${before} steps before`}{#if beforeSeen.length > 0}<span class="mini" aria-hidden="true"
                  >{#each beforeSeen.slice(-3) as item (item.id)}{#if shot}{#await shot(item.id) then src}<img
                          {src}
                          alt=""
                        />{:catch}{/await}{/if}{/each}{#if beforeSeen.length > 3}<span data-find-skip>+{beforeSeen.length - 3}</span>{/if}</span
                >{/if}</summary
            >
            <div class="cards">{#each runs.slice(0, hide) as run, n (n)}{@render runItem(run)}{/each}</div>
          </details>
        {/if}
        {#each runs.slice(hide) as run, n (hide + n)}{@render runItem(run)}{/each}
        {#if entry.notes.length > 0}
          <!-- What Ovra told the agent meanwhile, under the steps. -->
          <div class="burst-notes">{@render notesCards(entry.notes, true)}</div>
        {/if}
      </div>
    </details>
    {#if seen.length > 0}
      <!-- What it looked at stays in sight with the burst folded: the steps show each one under itself when open. -->
      <ul class="seen" aria-label="What {agent} looked at" data-testid="burst-seen">
        {#each seen as item (item.kind === "shot" ? `s${item.id}` : `v${item.path}`)}
          {#if item.kind === "shot" && shot}
            <!-- One the core no longer keeps (after a restart) leaves no empty place. -->
            {#await shot(item.id) then src}
              <li>
                <button type="button" class="thumb" title={item.name} aria-label="Look at {item.name}" onclick={() => lookAt(item)}
                  ><img {src} alt="" /></button
                >
              </li>
            {:catch}{/await}
          {:else if item.kind === "video"}
            {@const name = baseName(item.path)}
            <li>
              {#if plays(item.path)}
                <button type="button" class="thumb video" title={item.path} aria-label="Play video {name}" onclick={() => lookAt(item)}
                  ><Icon name="play" /><span class="caption">{name}</span></button
                >
              {:else}
                <span class="thumb video" title={item.path}><Icon name="play" /><span class="caption">{name}</span></span>
              {/if}
            </li>
          {/if}
        {/each}
      </ul>
    {/if}
  </li>
{/snippet}

<p class="spoken" aria-live="polite">{voice.text}</p>
<div class="frame" class:faded>
<!-- Focusable so arrow keys and Page Up/Down scroll it. A log, but not a
     live one: the line above speaks Claude's text, not every tool output.
     The log holds a list rather than being one, so the entries keep their
     list semantics (a role on the <ol> itself would drop them). -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div
  class="transcript"
  role="log"
  aria-live="off"
  aria-label="Transcript"
  tabindex="0"
  bind:this={box}
  {onscroll}
  data-testid="transcript"
  data-page-keys="a"
  data-reply-items={onreply ? "" : undefined}
  {@attach (el) => conversationCopy(el, sourceOf)}
>
<ol class="entries" class:show-undone={showUndone} bind:this={entriesEl}>
  {#if from > 0}
    <li class="earlier">
      <button type="button" class="btn quiet sm" data-testid="show-earlier" data-find-skip onclick={showEarlier}
        >Show earlier messages</button
      >
    </li>
  {/if}
  {#each drawn as entry, n (from + n)}
    {@const i = from + n}
    {@const turn = turnAt[i] ?? 0}
    {#each placed.homes.get(i) ?? [] as at (at)}{@const home = shown[at]}{#if home?.kind === "answer"}{@render answerCard(home, turnAt[at] ?? 0, at)}{/if}{/each}
    {#if i === waitsAt && waits}<li class="waits-at" data-mark="waits">{@render waits()}</li>{/if}
    {#if i === newAt}
      <NewLine />
    {/if}
    {#if undone && turn === undone.from && turnAt[i - 1] !== turn}
      <li class="set-back" data-testid="set-back-divider">
        <span class="divider"
          ><button type="button" class="btn quiet sm" aria-expanded={showUndone} onclick={() => (showUndone = !showUndone)}
            >{undoneCount === 1 ? "1 later message" : `${undoneCount} later messages`} (undone)</button
          >{#if onundo}<button type="button" class="btn sm" data-testid="undo-go-back" onclick={onundo}>Undo</button
            >{/if}</span
        >
      </li>
    {/if}
    {@const started = agentLine && (entry.kind === "steps" || entry.kind === "burst") ? spawnedIn(entry.steps) : []}
    {#if entry.kind === "steps" && entry.steps.length === 1 && entry.steps[0]}
      <li class="steps" class:undone={isUndone(turn)}>{@render card(entry.steps[0])}</li>
    {:else if entry.kind === "burst"}
      {@render burst(entry, turn, i === openBurst, shownWith.has(i + 1))}
    {:else if entry.kind === "steps"}
      <li class="steps" class:undone={isUndone(turn)}>
        <details class="group">
          <summary>{foldLabel(entry.steps)}{#if foldMeta(entry.steps)}<span class="meta">{foldMeta(entry.steps)}</span>{/if}</summary>
          <div class="cards">
            {#each entry.steps as step, n (n)}{@render card(step)}{/each}
          </div>
        </details>
      </li>
    {:else if entry.kind === "notes"}
      <!-- What Ovra told the agent: one quiet line; what the agent read, folded. -->
      <li class="notes" class:undone={isUndone(turn)}>
        {#if entry.notes.length === 1 && !entry.notes[0]?.rest}
          <span class="line">{notesLabel(entry.notes, titled)}</span>
        {:else}
          <details class="group">
            <summary>{notesLabel(entry.notes, titled)}</summary>
            <div class="cards">{@render notesCards(entry.notes, entry.notes.length > 1)}</div>
          </details>
        {/if}
      </li>
    {:else if entry.kind === "answer"}
      {#if !placed.moved.has(i)}{@render answerCard(entry, turn, i)}{/if}
    {:else}
      {@const message = entry.message}
      {@const sub = "parent" in message && message.parent ? "Subagent " : ""}
      <li
        class={isInterrupt(message) ? "interrupted" : message.kind}
        class:sub={sub !== ""}
        class:undone={isUndone(turn)}
        class:mine={message.kind === "user_text" && message.from === "person"}
        data-mark={message.kind === "user_text" && message.from === "person"
          ? "mine"
          : message.kind === "error" && !isInterrupt(message)
            ? "error"
            : undefined}
        data-copy-message={message.kind === "user_text" || message.kind === "assistant_text" ? i : undefined}
      >
        {#if message.kind === "user_text"}
          {@const brief = briefOf(message.text, message.from === "coordinator" || message.from === "ovra")}
          <!-- The person's own messages are chat bubbles on the right: no visible name (owner, 2026-12-02). -->
          <span class="who" class:visually-hidden={message.from === "person"}>{FROM[message.from]}</span>
          {#if brief}
            <!-- A long brief: its first sentence, and the rest once opened. -->
            <p class="brief-title">{brief.title}</p>
            <!-- Kept in the page while folded, so find in the conversation reaches it and opens it. -->
            <p
              hidden={!opened.has(message)}
              data-find-reveal
              {@attach (el) => {
                const open = () => opened.add(message);
                el.addEventListener("findreveal", open);
                return () => el.removeEventListener("findreveal", open);
              }}
            >{brief.rest}</p>
            <button
              type="button"
              class="more"
              data-find-skip
              aria-expanded={opened.has(message)}
              data-testid="brief-more"
              onclick={() => (opened.has(message) ? opened.delete(message) : opened.add(message))}
              >{opened.has(message) ? "Show less" : "Show all"}</button
            >
          {:else if message.from === "person" && editing === message}
            <!-- Edited in place, as in Claude's own app: the agent gets the new words as a note. -->
            <EditSent
              text={message.text}
              onsendfrom={onsendfrom && checkpoints.has(turn) && opens.has(message) && turn < lastTurn
                ? (text) => {
                    editing = null;
                    onsendfrom(turn, text);
                  }
                : undefined}
              oncancel={() => (editing = null)}
              onsave={(text) => {
                editing = null;
                void onedit?.(message, text);
              }}
            />
          {:else if message.from === "person"}
            <SentText
              text={message.text}
              note={contextNote(i)}
              onquote={(quote, el) => void showQuote(quote, el)}
              onopen={onlink && ((path) => onlink(linkTo(path)))}
            />
            {#if !sub}
              <MessageBar
                {sourceOf}
                onreply={onreply ? () => replyTo(plainChat(message.text), message.text) : undefined}
                onedit={onedit ? () => (editing = message) : undefined}
                onback={ongoback && checkpoints.has(turn) && opens.has(message)
                  ? () => ongoback(turn, message.text)
                  : undefined}
              />
            {/if}
            {#if message.at_ms}<SentAt at={message.at_ms} end edited={editedMessages.has(message)} />{/if}
          {:else}
            <p>{message.text}</p>
          {/if}
        {:else if message.kind === "assistant_text"}
          <!-- A dialog: the agent speaks on the left, the person on the right, so its
               name is said once, in the reply box; only a subagent is named (owner, 2026-12-06). -->
          {@const hooked = placed.hooks.get(i)}
          {@const answer = hooked === undefined ? undefined : shown[hooked]}
          {#if hooked !== undefined && answer?.kind === "answer"}
            {@const question = answer.question ?? asked(answer.of)}
            <!-- What it answers, as Claude's own footnote: a press shows the answered card (owner, 2026-12-10). -->
            <button type="button" class="answers" data-testid="answers-question" data-find-skip onclick={() => showAnswer(hooked)}
              ><span class="bend" aria-hidden="true"></span><span class="visually-hidden">{"Answers "}</span><span class="t"
                >{question ? askLines({ text: question }).title : answer.text}</span
              ></button
            >
          {/if}
          <span class="who" class:visually-hidden={sub === ""}>{sub}{agent}</span>
          <AgentText
            text={message.text}
            {onlink}
            onanswer={message === lastAnswer ? onanswer : undefined}
            onstart={message === lastAnswer ? onstartitems : undefined}
            {answered}
            typed={sub ? [] : (typedAfter.get(message) ?? [])}
            asks={sub ? [] : asks}
            onsend={sub ? undefined : onsendanswers}
            settled={settled || message !== latestAnswer}
            {toLead}
            asksOnBoard={asksOnBoard && !sub && !toLead}
            onreply={sub || !onreply ? undefined : replyTo}
          />
          {@const pictures = shownWith.get(i)}
          {#if pictures}
            <!-- What it showed you, under what it says of it: one height, side by side, each with its caption. -->
            <ul class="shown" aria-label="Pictures {agent} showed you" data-testid="shown-pictures">
              {#each pictures as item (item.id)}
                {#await shot?.(item.id) then src}
                  {#if src}
                    <li>
                      <button type="button" class="shown-picture" aria-label="Look at {item.caption}" onclick={() => lookAt(item)}
                        ><img {src} alt={item.caption} /><span class="caption">{item.caption}</span></button
                      >
                    </li>
                  {/if}
                {:catch}{/await}
              {/each}
            </ul>
          {/if}
          {#if !sub}
            <Reactions
              reactions={reactionsOf(message)}
              {agent}
              onreact={onreact ? (emoji, on) => onreact(message, emoji, on) : undefined}
            />
          {/if}
          <!-- After the answer, so it reads in order; drawn over its top right corner, shown on hover or focus. -->
          <MessageBar
            {sourceOf}
            onreact={onreact && !sub ? (emoji) => onreact(message, emoji, true) : undefined}
            onreply={onreply && !sub ? () => replyTo(plainChat(message.text), message.text) : undefined}
          />
          {#if message.at_ms}<SentAt at={message.at_ms} />{/if}
        {:else if message.kind === "compacted"}
          {@const text = compactedText(message, agent)}
          <span class="divider" title={text.title} data-testid="context-compacted" data-forgets>{text.line}</span>
        {:else if message.kind === "cleared"}
          <span
            class="divider"
            title="{agent} remembers nothing from above this line"
            data-testid="conversation-cleared"
            data-forgets
            >New conversation</span
          >
        {:else if message.kind === "command_stopped"}
          <span
            class="divider"
            title="Commands here have no terminal, so nobody could type into {message.program}. {agent} got the reason."
            data-testid="command-stopped"
            >Ovra stopped {message.program} after {message.seconds} s: it waited for input</span
          >
        {:else if message.kind === "plan_limit"}
          <span class="divider" title={message.message} data-testid="plan-limit"
            >Plan limit reached · resets {aheadText(message.resets_at_ms, Date.now())}</span
          >
        {:else if isInterrupt(message)}
          <p>You interrupted this turn.</p>
        {:else if message.kind === "error"}
          <!-- A sign-in problem is explained once, above the transcript. -->
          <span class="who">Error</span>
          <p>{isAuthFailure(message.message) ? "Account signed out" : message.message}</p>
          {#if onretry && lastError === entry && !isAuthFailure(message.message)}
            <button type="button" class="btn sm retry" data-find-skip onclick={onretry}>Retry</button>
          {/if}
        {/if}
      </li>
      {#if message.kind === "user_text"}
        {@const reacted = reactionsOf(message)}
        <!-- The agent's reactions to what it got, under the bubble. -->
        {#if reacted.length > 0}<li class="reacted" class:undone={isUndone(turn)}>
            <Reactions reactions={reacted} {agent} mine={message.from === "person"} />
          </li>{/if}
      {/if}
    {/if}
    {#if started.length > 0 && agentLine}
      <li class="started" class:undone={isUndone(turn)} data-testid="started-agents">
        {#each started as id (id)}{@render agentLine(id)}{/each}
      </li>
    {/if}
  {/each}
  {#if failure}
    <!-- The session failed before its transcript said why (at start, or a resume Ovra tried): say it here, not only in a toast. -->
    <li class="error" data-testid="session-failure" data-mark="error">
      <span class="who">Error</span>
      <p title={failure}>{isAuthFailure(failure) ? "Account signed out" : plainError(failure)}</p>
    </li>
  {/if}
  {#if status}<LiveActivity {agent} {status} {messages} {partial} {root} {stuck} {onlink} line={live} />{/if}
  {#if waits && waitsAt < 0}<li class="waits-at" data-mark="waits">{@render waits()}</li>{/if}
  {#if tail}<li class="tail">{@render tail()}</li>{/if}
</ol>
</div>
{#if onreply}<ReplyPoint root={box} onreply={replyTo} />{/if}
<ScrollMarks scroller={box} content={entriesEl} onjump={() => follower?.stop()} />
{#if detached}
  <!-- A small round button floating over the log's corner, with no strip
       behind it: the text stays in sight around it. After the log in the DOM,
       so Tab reaches it last. The frame's min-height keeps it off the reply box. -->
  {@const label = `${fresh > 0 ? `${fresh} new · ` : ""}Jump to latest`}
  <button type="button" class="jump" class:fresh={fresh > 0} data-testid="jump-to-latest" aria-label={label} title={label} onclick={jump}
    >{#if fresh > 0}<span aria-hidden="true">{fresh} new</span>{/if}<Icon name="chevron" small /></button
  >
{/if}
</div>

<style>
  /* Nothing waits (AskCards drew nothing): no room for it. */
  .waits-at:empty {
    display: none;
  }
  /* Never squeezed to nothing by the cards under it: they scroll instead. */
  .frame {
    position: relative;
    flex: 1;
    min-height: 96px;
    display: flex;
    flex-direction: column;
  }
  .jump {
    position: absolute;
    right: 12px;
    bottom: 8px;
    z-index: 1;
    width: var(--ctl);
    height: var(--ctl);
    padding: 0;
    display: grid;
    place-items: center;
    color: var(--text-2);
    background: var(--s3);
    border: none;
    border-radius: 50%;
    /* Lifted off the text it floats over, as popovers are. */
    box-shadow: var(--card-shadow);
  }
  .jump:hover {
    color: var(--text);
    background: var(--s4);
  }
  /* New messages below: the count in words, on a pill that grows from the circle. */
  .jump.fresh {
    width: auto;
    padding: 0 var(--sp-2) 0 var(--sp-3);
    display: flex;
    gap: var(--sp-1);
    align-items: center;
    font: var(--t-small);
    color: var(--accent);
    border-radius: var(--r-pill);
  }
  .divider {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    font-size: var(--fs-ui-sm);
    color: var(--text-2);
  }
  .divider::before,
  .divider::after {
    content: "";
    flex: 1;
    height: 1px;
    background: var(--s3);
  }
  /* The message's toolbar (MessageBar) is drawn over it, its time (SentAt) under it. */
  .assistant_text {
    position: relative;
  }
  /* The talk is larger than the lines about the work around it (owner picked E, 2026-12-10). */
  .assistant_text {
    font: var(--t-talk);
  }
  /* Messages stand apart as in Claude's own app: steps sit close, a message has a line's room
     above it, and below it unless a message follows. That room holds the toolbar's upper half
     and the time, so neither covers words (owner, 2026-12-08). */
  .assistant_text,
  .user_text {
    margin-top: var(--sp-4);
  }
  :is(.assistant_text, .user_text):not(:has(+ :is(.assistant_text, .user_text, .reacted))),
  .reacted {
    margin-bottom: var(--sp-4);
  }
  /* Turns a go-back undid: folded into one line, and when opened set apart by tone. */
  .undone {
    opacity: 0.6;
  }
  .entries:not(.show-undone) > .undone {
    display: none;
  }
  .object {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--mono);
    font-size: var(--fs-ui-sm);
  }
  /* Right to left, so the ellipsis eats the folders, not the file's name. */
  .object.path {
    direction: rtl;
    text-align: left;
  }
  .step > summary .label.verb {
    flex: none;
  }
  .meta {
    flex: none;
    margin-left: auto;
    font-variant-numeric: tabular-nums;
  }
  .retry {
    margin-top: var(--sp-2);
    height: var(--ctl);
    padding: 0 var(--sp-3);
    font: inherit;
    font-size: var(--fs-ui);
    color: var(--text);
    background: var(--s3);
    border: none;
    border-radius: var(--r-control);
  }
  /* Positioned, so the hidden labels in it (.visually-hidden, absolute) stay
     inside the log that scrolls: placed by a box outside it, they stuck out
     below it and made the page around it scroll too, over a window of blank. */
  .transcript {
    position: relative;
    margin: 0;
    /* Room under the last line as the Coordinator's (Centre.svelte), inside the box that
       scrolls: the text passes through it right up to the reply box. */
    /* Room above the first line: the centre's (--scroll-start, Centre.svelte), so a task starts
       where the Coordinator does. */
    padding: var(--scroll-start, var(--sp-1)) var(--sp-4) var(--scroll-end-chat);
    /* A pinned burst line never covers what focus or a find moves to. */
    scroll-padding-top: var(--ctl);
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    overflow: auto;
    flex: 1;
    /* The panel keeps the reply box in sight: the transcript gives way. */
    min-height: 0;
  }
  /* The list lays out as the log's own children. */
  .entries {
    display: contents;
    list-style: none;
  }
  .earlier {
    align-self: center;
  }
  /* The top line fades out under what sits above: a band of the island's colour over the log.
     Not a mask on the log: a mask on the box that scrolls makes WebKit repaint all of it at each
     scrolled pixel (a long task scrolled at 25 ms a frame, 17 ms with the band). */
  .frame.faded::before {
    content: "";
    position: absolute;
    inset: 0 0 auto;
    z-index: 1;
    /* No deeper than the room above the first line: a deeper band hid the line under the header. */
    height: var(--sp-3);
    background: linear-gradient(var(--s1), transparent);
    pointer-events: none;
  }
  @media (forced-colors: active) {
    .frame.faded::before {
      display: none;
    }
  }
  .transcript:focus-visible {
    outline-offset: -2px;
  }
  .spoken {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
    -webkit-user-select: none;
    user-select: none;
  }
  summary {
    cursor: pointer;
  }
  .who {
    display: block;
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  p,
  pre {
    margin: 2px 0 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  /* What the person wrote stands apart by tone, and each new turn by room above it. */
  .user_text {
    padding: var(--sp-3) var(--sp-4);
    background: var(--s3);
    border-radius: var(--r-lg);
  }
  /* The person's own message: a bubble on the right, as wide as its words, as on the Coordinator page. */
  .user_text.mine {
    position: relative;
    /* Your words in a calm green bubble, as on the Coordinator page (owner picked E, 2026-12-10). */
    padding: var(--sp-3) var(--sp-5);
    font: var(--t-talk);
    background: var(--bubble);
    border-radius: var(--r-bubble);
    width: fit-content;
    max-width: 85%;
    margin-left: auto;
  }
  .user_text.mine:has(:global(.edit-field)) {
    width: 85%;
  }
  .brief-title {
    font-weight: 600;
  }
  .more {
    all: unset;
    margin-top: var(--sp-1);
    color: var(--accent);
    font-size: var(--fs-ui);
    cursor: pointer;
  }
  .more:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
    border-radius: var(--r-xs);
  }
  /* Right under the message it is on. */
  .reacted {
    margin-top: calc(-1 * var(--sp-1));
  }
  .error {
    margin-top: var(--sp-2);
  }
  /* The line over the lead's reply that names the question it answers, as Claude's own footnote. */
  .answers {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    max-width: 100%;
    margin: 0 0 var(--sp-1);
    padding: 0 var(--sp-1) 0 0;
    color: var(--text-2);
    font: var(--t-small);
    text-align: start;
    background: none;
    border: 0;
    border-radius: var(--r-xs);
    cursor: pointer;
  }
  .answers:hover {
    color: var(--text);
  }
  .answers .t {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .answers .bend {
    flex: none;
    align-self: flex-start;
    width: 12px;
    height: 0.75lh;
    margin-top: 0.35lh;
    border-top: 1.5px solid var(--text-3);
    border-left: 1.5px solid var(--text-3);
    border-top-left-radius: 6px;
    opacity: 0.7;
  }
  .board-answer {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--sp-1);
    width: fit-content;
    max-width: 85%;
    margin-left: auto;
    padding: var(--sp-3) var(--sp-5);
    border-radius: var(--r-bubble);
    background: var(--bubble);
  }
  .board-answer:not(:first-child) {
    margin-top: var(--sp-3);
  }
  /* The question it answers, quiet, at most two lines. */
  .asked {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    margin: 0;
    font: var(--t-line);
    color: var(--text-2);
  }
  .board-answer .said {
    margin: 0;
    font: var(--t-talk);
  }
  .board-answer.skipped .said {
    color: var(--text-2);
  }
  /* Several options picked: one under another, as the person would list them. */
  .board-answer .several {
    padding: 0;
    list-style: none;
  }
  /* Agents it started hang under the steps, as the Coordinator's tasks do under its lines. */
  .started {
    display: flex;
    flex-direction: column;
  }
  .burst-notes {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
  }
  /* Steps are quiet one-liners: what Claude says is the text to read. */
  .steps,
  .notes,
  .interrupted,
  .compacted,
  .cleared {
    font: var(--t-line);
    color: var(--text-2);
  }
  .step > summary,
  .group > summary {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-height: var(--ctl-sm);
    min-width: 0;
    list-style: none;
    border-radius: var(--r-control);
  }
  .step > summary::-webkit-details-marker,
  .group > summary::-webkit-details-marker {
    display: none;
  }
  .step > summary:hover,
  .group > summary:hover {
    color: var(--text);
  }
  /* A picture keeps its own shape: bounded alone, a thumbnail in a list of steps (owner, 2026-12-08). */
  .shot {
    display: block;
    /* In a column of cards a flex item stretches across. */
    align-self: flex-start;
    margin: var(--sp-1) 0 var(--sp-2) var(--sp-5);
    padding: 0;
    background: none;
    border: 1px solid var(--separator);
    border-radius: var(--r-control);
    overflow: hidden;
    cursor: zoom-in;
  }
  .shot:hover {
    border-color: var(--text-3);
  }
  .shot img {
    display: block;
    width: auto;
    height: auto;
    max-width: min(100%, 30rem);
    max-height: 20rem;
  }
  /* Under its step, a picture is a tile as on the burst's line. */
  .cards .shot img {
    width: 6.5rem;
    height: 4.5rem;
    object-fit: cover;
    object-position: top;
  }
  .step > summary .label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* A group's chevron is the shared one (theme.css): right, down when open. */
  .group > summary::before {
    margin-right: 0;
  }
  /* A burst of work: a chevron that turns down when open, the words, the time at the end (concept B). */
  .burst > summary {
    min-height: var(--ctl);
    padding-inline: var(--sp-1);
    margin-inline: calc(-1 * var(--sp-1));
  }
  .burst > summary:hover {
    background: var(--hover);
  }
  /* An open burst sits on a panel of its own, its line pinned at the top while its steps scroll by (owner, variant C).
     Its tint lies between --s1 and --s3 in both themes, so --text-2 on it keeps 4.5:1; control corners, as the owner's variant. */
  .burst {
    --burst-bg: color-mix(in oklab, var(--s1), var(--text) 5%);
  }
  .burst[open] {
    margin-inline: calc(-1 * var(--sp-2));
    padding: 0 var(--sp-2) var(--sp-2);
    background: var(--burst-bg);
    border-radius: var(--r-control);
  }
  .burst[open] > summary {
    position: sticky;
    top: 0;
    z-index: 1;
    margin-inline: calc(-1 * var(--sp-2));
    padding-inline: var(--sp-2);
    background: var(--burst-bg);
    border-radius: var(--r-control);
  }
  .burst[open] > summary:hover {
    background: var(--s4);
  }
  .burst[open] > summary .label {
    flex: 1;
  }
  /* Said by the line, not part of its words (copy, find): a screen reader hears the line is expanded. */
  .burst[open] > summary::after {
    content: "Fold" / "";
    flex: none;
    padding-left: var(--sp-3);
    font-size: var(--fs-ui-sm);
  }
  .mini {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-1);
    margin-left: var(--sp-2);
  }
  .mini img {
    display: block;
    width: auto;
    height: 1rem;
    max-width: 2rem;
    border-radius: var(--r-xs);
  }
  /* Three tones of work (owner, 2026-12-08: "the text runs together"): the agent's words in --text,
     a burst's line in --text-2 at weight 500, its steps smaller and set in; the live line is --text (LiveActivity). */
  .burst > summary .label {
    font-weight: 500;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .turn {
    display: grid;
    flex: none;
  }
  .burst[open] > summary .turn {
    transform: rotate(90deg);
  }
  /* One even grid of tiles (owner, 2026-12-08: no stray wide or tiny ones): each picture
     fills its tile from the top, a video is its play mark and its name. */
  .seen {
    --thumb-h: 4.5rem;
    --thumb-w: 6.5rem;
    display: grid;
    grid-template-columns: repeat(auto-fill, var(--thumb-w));
    gap: var(--sp-2);
    margin: var(--sp-1) 0 var(--sp-2) var(--sp-5);
    padding: 0;
    list-style: none;
  }
  .burst[open] + .seen,
  .seen:not(:has(li)) {
    display: none;
  }
  /* Pictures it showed you, under its answer: one height, each keeps its shape, its caption under it. */
  .shown {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: var(--sp-3);
    margin: var(--sp-3) 0 0;
    padding: 0;
    list-style: none;
  }
  .shown-picture {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    max-width: 100%;
    padding: 0;
    color: var(--text-2);
    font: inherit;
    font-size: var(--fs-ui-sm);
    text-align: start;
    background: none;
    border: 0;
    cursor: zoom-in;
  }
  .shown-picture img {
    display: block;
    height: 16rem;
    width: auto;
    max-width: 100%;
    object-fit: contain;
    border: 1px solid var(--separator);
    border-radius: var(--r-control);
  }
  .shown-picture:hover img {
    border-color: var(--text-3);
  }
  .shown-picture:hover {
    color: var(--text);
  }
  .shown-picture .caption {
    max-width: 16rem;
  }
  .thumb {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--sp-1);
    box-sizing: border-box;
    width: var(--thumb-w);
    height: var(--thumb-h);
    padding: 0;
    color: var(--text-2);
    font: inherit;
    font-size: var(--fs-ui-sm);
    background: var(--s2);
    border: 1px solid var(--separator);
    border-radius: var(--r-control);
    overflow: hidden;
    cursor: pointer;
  }
  .thumb img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: top;
  }
  .thumb.video {
    padding: 0 var(--sp-2);
  }
  .thumb .caption {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  span.thumb {
    cursor: default;
  }
  .thumb:hover {
    color: var(--text);
    border-color: var(--text-3);
  }
  .burst > .cards {
    margin: var(--sp-1) 0 var(--sp-2) var(--sp-2);
    padding-left: var(--sp-3);
    font-size: var(--fs-ui-sm);
  }
  .cards {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin: var(--sp-1) 0 0 var(--sp-3);
  }
  .flag {
    flex: none;
    color: var(--danger);
  }
  .flag.quiet {
    color: var(--text-2);
  }
  .raw > summary {
    width: fit-content;
  }
  .body {
    margin: var(--sp-1) 0 var(--sp-1) var(--sp-6);
  }
  .open-file {
    margin-bottom: var(--sp-1);
  }
  .action {
    color: var(--text);
    font-family: var(--mono);
  }
  .detail .label {
    color: var(--text-2);
  }
  /* Read character by character: l and I, 0 and O must differ. */
  .detail .literal {
    font-family: var(--mono);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .detail {
    color: var(--text);
  }
  .sub {
    padding-left: var(--sp-3);
    box-shadow: inset 2px 0 var(--s4);
  }
  .error {
    padding: var(--sp-2) var(--sp-3);
    background: var(--s2);
    border-radius: var(--radius);
  }
  .error .who {
    color: var(--danger);
    font-weight: 600;
  }
  pre {
    max-height: 200px;
    overflow: auto;
    font-size: var(--fs-ui);
    background: var(--s2);
    padding: var(--sp-2) var(--sp-2);
    border-radius: var(--radius-sm);
  }
</style>
