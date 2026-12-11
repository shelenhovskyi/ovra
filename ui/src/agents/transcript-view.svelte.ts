// What a session's conversation (Transcript.svelte) shows, worked out from its
// messages without the DOM: the entries and their folds, which of them are
// drawn while a long conversation opens or the person scrolls up, where
// answers and what waits stand, the "New" line, the turns a go-back undid
// and what the live region reads. The component keeps the scroll, focus and
// observers; this model is tested on its own (docs/roadmap-next.md).

import { untrack } from "svelte";
import type { AgentMessage, AgentStatus } from "../lib/protocol";
import { turnsOf } from "./checkpoints";
import { isInterrupt, withoutEchoes } from "./errors";
import { plainChat } from "./markdown";
import { quotedAnswers } from "./quote";
import { asksAgain, cardAnswersOnly } from "./sections";
import { allSeen, type Seen, shownIn } from "./seen";
import { isBusy } from "./status";
import { type Burst, entries, bursts as joinBursts, keepSame, ownWords, type Step } from "./steps";
import { spawnedAgent } from "./tool-results";

/** What the model reads from the component's props, each time it is asked. */
export type TranscriptInput = {
  messages: AgentMessage[];
  /** The provider's display name, for the live region. */
  agent: string;
  /** Every run of steps between two messages folds into one line (the task sheet). */
  bursts: boolean;
  status: AgentStatus | null;
  /** The first message the person had not seen when the conversation opened. */
  newFrom: number | null;
  /** The turns a go-back undid. */
  undone: { from: number; to: number } | null;
  /** Something waits for the person, since `waitsSince` (ms). */
  waits: boolean;
  waitsSince: number | null;
  /** When a board question was asked (ms), by its id. */
  askedAt: (id: string) => number | null;
  /** Screenshots can be read: pictures show. */
  shots: boolean;
  /** Whether a video the agent named can play. */
  plays: (path: string) => boolean;
};

type Entry = ReturnType<typeof entries>[number] | Burst;

/**
 * A long conversation opens with its last `SOON` entries, about a screen, and draws the rest of its
 * `FIRST`, `SOON` at a time after each frame: drawing 60 rich entries before the first frame took
 * 80-150 ms of each switch to it (tests/e2e/ux/switch.ts). Older ones come `MORE` at a time.
 */
const SOON = 15;
const FIRST = 60;
const MORE = 60;
const MAX_OUTPUT = 2000;
const MAX_SPOKEN = 300;

/**
 * A turn's end draws nothing: the next message already says the turn ended,
 * and a stopped or failed turn says so in its own row (owner, 2026-12-04:
 * a line between every two replies was noise). Kinds that mark a place in the
 * conversation show no line of their own (a go-back shows as its fold).
 */
const HIDDEN = new Set<AgentMessage["kind"]>(["started", "turn_end", "went_back", "went_back_undone"]);

/** A long output's start and its end, where errors and summaries are; the middle is left out. */
export function clip(text: string): string {
  if (text.length <= MAX_OUTPUT) return text;
  const head = MAX_OUTPUT / 4;
  const tail = MAX_OUTPUT - head;
  return `${text.slice(0, head)}\n… ${text.length - MAX_OUTPUT} characters left out …\n${text.slice(-tail)}`;
}

export function lines(text: string): string {
  const n = text.split("\n").length;
  return n === 1 ? "1 line" : `${n} lines`;
}

export const baseName = (path: string) => path.slice(path.lastIndexOf("/") + 1);

export const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

/**
 * Whether a step's file is one "Open" can show: a plain path, relative to
 * the session's folder or absolute (outside it, the core refuses keys and
 * Ovra's own data), never an address.
 */
export function canOpen(path: string): boolean {
  return !/[\\?#%]|^[a-z][a-z0-9+.-]*:/i.test(path) && !path.split("/").includes("..");
}

/** The file a step works on, in full, for its tooltip. */
export function fileOf(step: Step): string | null {
  return step.use?.call?.paths?.[0] ?? null;
}

/** The agents a run of steps started, by session id, each once. */
export function spawnedIn(steps: readonly Step[]): string[] {
  const ids = steps.flatMap((step) => {
    const id = step.result ? spawnedAgent(step.use?.name, step.result.output, step.result.is_error) : null;
    return id ? [id] : [];
  });
  return [...new Set(ids)];
}

/** The message an entry starts with. */
export function firstOf(entry: Entry): AgentMessage | null | undefined {
  return entry.kind === "message"
    ? entry.message
    : entry.kind === "notes" || entry.kind === "answer" || entry.kind === "burst"
      ? entry.first
      : (entry.steps[0]?.use ?? entry.steps[0]?.result);
}

const isTalk = (e: Entry, after: number) =>
  e.kind === "message" &&
  (e.message.kind === "user_text" || e.message.kind === "assistant_text") &&
  (e.message.at_ms ?? 0) > after;

export class TranscriptModel {
  readonly #in: () => TranscriptInput;
  /** The entries last shown: their rows need no update when a message comes (`keepSame`). */
  #previous: ReturnType<typeof entries> = [];

  constructor(input: () => TranscriptInput) {
    this.#in = input;
  }

  get #props(): TranscriptInput {
    return this.#in();
  }

  get #messages() {
    return this.#props.messages;
  }

  readonly shown = $derived.by(() => {
    const messages = this.#messages;
    // Answers given on a report's Needs you cards show on those cards, not again as the person's message.
    const onCards = cardAnswersOnly(messages);
    // A turn's end goes in: `entries` reads where turns start from it, and draws none.
    const next = entries(
      withoutEchoes(messages).filter((m) => (m.kind === "turn_end" || !HIDDEN.has(m.kind)) && !onCards.has(m)),
    );
    this.#previous = keepSame(this.#previous, next);
    return this.#props.bursts ? joinBursts(this.#previous) : this.#previous;
  });

  /**
   * The pictures the agent showed the person on purpose (`show_image`), drawn
   * under the answer that follows their steps, with its captions, rather than
   * on the steps' line above it (owner, 2026-12-08): by the answer's index.
   */
  readonly shownWith = $derived.by(() => {
    const out = new Map<number, (Seen & { kind: "shot"; caption: string })[]>();
    if (!this.#props.shots) return out;
    const shown = this.shown;
    shown.forEach((entry, i) => {
      if (entry.kind !== "burst" && entry.kind !== "steps") return;
      const next = shown[i + 1];
      if (next?.kind !== "message" || next.message.kind !== "assistant_text" || next.message.parent) return;
      const pictures = shownIn(entry.steps);
      if (pictures.length > 0) out.set(i + 1, pictures);
    });
    return out;
  });

  /** Every picture and video the agent looked at, in order, each once: what ← and → page through. */
  readonly media = $derived.by(() => {
    const { shots, plays } = this.#props;
    return allSeen(this.shown.flatMap((e) => (e.kind === "burst" || e.kind === "steps" ? e.steps : []))).filter(
      (item) => (item.kind === "shot" ? shots : plays(item.path)),
    );
  });

  /** The conversation's first message: a new one is another conversation (or the same one read again). */
  readonly head = $derived(this.#messages[0]);
  /** How many entries there were when this conversation was first drawn: new ones join below. */
  readonly #base = $derived.by(() => {
    void this.head;
    return untrack(() => this.shown.length);
  });
  /** The older entries the person asked for, in this conversation. */
  #older = $state.raw<{ head: AgentMessage | undefined; count: number }>({ head: undefined, count: 0 });
  /**
   * Where the drawn entries start once the oldest went, in this conversation: while the person
   * follows the end, entries over `FIRST + MORE` go from the top, so a task that runs for hours
   * costs as little per new message as a fresh one.
   */
  #trim = $state.raw<{ head: AgentMessage | undefined; at: number }>({ head: undefined, at: 0 });
  /** How many of its last entries this conversation draws so far, up to `FIRST`: `SOON` as it opens. */
  #warmed = $state.raw<{ head: AgentMessage | undefined | null; count: number }>({ head: null, count: SOON });

  readonly #start = $derived(Math.max(this.#base, this.#trim.head === this.head ? this.#trim.at : 0));
  readonly #first = $derived(this.#warmed.head === this.head ? this.#warmed.count : SOON);
  readonly #olderCount = $derived(this.#older.head === this.head ? this.#older.count : 0);
  /** The first entry drawn. */
  readonly from = $derived(
    Math.min(Math.max(0, this.#start - this.#first - this.#olderCount), Math.max(0, this.shown.length - this.#first)),
  );
  readonly drawn = $derived(this.from > 0 ? this.shown.slice(this.from) : this.shown);

  /** Whether this conversation started drawing its first entries. */
  get warming(): boolean {
    return this.#warmed.head === this.head;
  }

  /** Draws all of this conversation's first `FIRST` entries at once. */
  warmAll(): void {
    this.#warmed = { head: this.head, count: FIRST };
  }

  /** Starts drawing this conversation with its last `SOON` entries. */
  warmSoon(): void {
    this.#warmed = { head: this.head, count: SOON };
  }

  /** Draws `SOON` more of the first `FIRST`, for conversation `head`; false once there are no more. */
  warmMore(head: AgentMessage | undefined): boolean {
    if (this.#warmed.head !== head || this.#warmed.count >= FIRST || this.from === 0) return false;
    this.#warmed = { head, count: this.#warmed.count + SOON };
    return true;
  }

  /** Draws `MORE` older entries above. */
  showEarlier(): void {
    if (this.from === 0) return;
    this.#warmed = { head: this.head, count: FIRST };
    this.#older = { head: this.head, count: this.#olderCount + MORE };
  }

  /** Draws every older entry (find, a quote, the "New" line far up). */
  showAll(): void {
    this.#older = { head: this.head, count: this.shown.length };
  }

  /** Older entries the person asked for stay, and so does all of it while they read up (`detached`). */
  trimTop(detached: boolean): void {
    const count = this.shown.length;
    if (detached || this.#olderCount > 0 || count - this.from <= FIRST + MORE) return;
    this.#trim = { head: this.head, at: count };
  }

  /**
   * The entry what waits goes before: the first message after it began to wait, or after the agent's latest
   * answer with a Needs you, if later (it asks those questions again there, as when the person asks what waits:
   * the cards follow it, so the questions it names are under it, not far up); -1 after them all.
   */
  readonly waitsAt = $derived.by(() => {
    const { waits, waitsSince } = this.#props;
    if (!waits || waitsSince === null) return -1;
    const since = Math.max(waitsSince, this.#askedAgain);
    const at = this.shown.findIndex((e) => isTalk(e, since));
    return at < 0 ? -1 : Math.max(at, this.from);
  });

  /** When the agent last wrote an answer with a Needs you (ms), -1 if never (`asksAgain`). */
  readonly #askedAgain = $derived.by(() => {
    for (let i = this.shown.length - 1; i >= 0; i--) {
      const e = this.shown[i];
      if (e?.kind !== "message" || e.message.kind !== "assistant_text" || e.message.parent) continue;
      if (asksAgain(e.message.text)) return e.message.at_ms ?? -1;
    }
    return -1;
  });

  /**
   * Answers given on a question's card stand where the card stood, not at the end where they were sent, with
   * other lines between them and the question (owner, 2026-12-10): `homes` holds them by the entry they go
   * before, `moved` the ones taken from their own place, and `hooks` the lead's next message after each one
   * moved, which opens with a line naming the question it answers.
   */
  readonly placed = $derived.by(() => {
    const homes = new Map<number, number[]>();
    const moved = new Set<number>();
    const hooks = new Map<number, number>();
    const { askedAt } = this.#props;
    const shown = this.shown;
    shown.forEach((entry, i) => {
      if (entry.kind !== "answer" || !entry.of) return;
      const asked = askedAt(entry.of);
      if (asked === null) return;
      const home = shown.findIndex((e, j) => j < i && isTalk(e, asked));
      if (home < 0 || home < this.from) return;
      homes.set(home, [...(homes.get(home) ?? []), i]);
      moved.add(i);
      const next = shown.findIndex(
        (e, k) => k > i && e.kind === "message" && e.message.kind === "assistant_text" && !e.message.parent,
      );
      if (next >= 0 && !hooks.has(next)) hooks.set(next, i);
    });
    return { homes, moved, hooks };
  });

  /** The Markdown the message at `key` (its index in `shown`) was written in, for Copy as Markdown. */
  sourceOf(key: string): string | null {
    const entry = this.shown[Number(key)];
    return entry?.kind === "message" && "text" in entry.message ? entry.message.text : null;
  }

  /** The items Ovra sent with the person's message at `i`: its context note, just after it. */
  contextNote(i: number): string | undefined {
    const next = this.shown[i + 1];
    if (next?.kind !== "notes") return undefined;
    return next.notes.find((note) => note.line === "Context sent")?.rest;
  }

  /** The entry that shows message `index` (in `messages`); -1 when none does. */
  entryOf(index: number): number {
    const message = this.#messages[index];
    if (!message) return -1;
    return this.shown.findIndex((entry) => entry.kind === "message" && entry.message === message);
  }

  readonly #turnOf = $derived(turnsOf(this.#messages));

  /** While the agent works, the burst it is in stays open: its steps show as they happen. */
  readonly openBurst = $derived(
    this.#props.bursts && isBusy(this.#props.status) && this.shown.at(-1)?.kind === "burst"
      ? this.shown.length - 1
      : -1,
  );

  /** Each entry's turn, from 1; 0 before the first message. */
  readonly turnAt = $derived(
    this.shown.map((entry) => {
      const key = firstOf(entry);
      return key ? (this.#turnOf.get(key) ?? 0) : 0;
    }),
  );

  /**
   * The entry the "New" line goes above: the first that starts at or after message `newFrom`.
   * None once the person wrote after it: they read up to there.
   */
  readonly newAt = $derived.by(() => {
    const { newFrom } = this.#props;
    const messages = this.#messages;
    if (newFrom === null || newFrom >= messages.length) return -1;
    for (let m = newFrom; m < messages.length; m++) {
      const message = messages[m];
      if (message?.kind === "user_text" && message.from === "person") return -1;
    }
    const at = new Map(messages.map((m, i) => [m, i]));
    return this.shown.findIndex((entry) => {
      const key = firstOf(entry);
      return key != null && (at.get(key) ?? -1) >= newFrom;
    });
  });

  /** The person's first message in each turn: "Go back to here" sits on it. */
  readonly opens = $derived.by(() => {
    const seen = new Set<number>();
    const out = new Set<AgentMessage>();
    for (const message of this.#messages) {
      const turn = this.#turnOf.get(message) ?? 0;
      if (message.kind !== "user_text" || message.from !== "person" || seen.has(turn)) continue;
      seen.add(turn);
      out.add(message);
    }
    return out;
  });

  /** How many messages the go-back fold holds: the person's and the agent's words. */
  readonly undoneCount = $derived.by(() => {
    const { undone } = this.#props;
    if (undone === null) return 0;
    return this.#messages.filter((m) => {
      const turn = this.#turnOf.get(m) ?? 0;
      return (m.kind === "user_text" || m.kind === "assistant_text") && turn >= undone.from && turn <= undone.to;
    }).length;
  });

  isUndone(turn: number): boolean {
    const { undone } = this.#props;
    return undone !== null && turn >= undone.from && turn <= undone.to;
  }

  /** The latest turn: an edit of an earlier message may go back and send from there. */
  readonly lastTurn = $derived(Math.max(0, ...this.#turnOf.values()));

  /** The last thing the agent said, for the live region. */
  readonly #lastSaid = $derived.by(() => {
    const messages = this.#messages;
    for (let i = messages.length - 1; i >= 0; i--) if (messages[i]?.kind === "assistant_text") return messages[i];
    return undefined;
  });
  /** Worked out again only when the agent says something new, not at each of its steps. */
  readonly spoken = $derived.by(() => {
    const said = this.#lastSaid;
    if (said?.kind !== "assistant_text") return "";
    const text = plainChat(said.text);
    return `${this.#props.agent}: ${text.length > MAX_SPOKEN ? `${text.slice(0, MAX_SPOKEN)}…` : text}`;
  });

  /** The agent's last answer, after the person's last message: its report sections offer what to do next. */
  readonly lastAnswer = $derived.by(() => {
    const messages = this.#messages;
    for (let n = messages.length - 1; n >= 0; n--) {
      const m = messages[n];
      if (!m || m.kind === "user_text") return null;
      if (m.kind === "assistant_text" && !m.parent) return m;
    }
    return null;
  });

  /** The agent's latest answer, even with the person's card answers after it: the one whose Needs you may still wait. */
  readonly latestAnswer = $derived.by(() => {
    const messages = this.#messages;
    for (let n = messages.length - 1; n >= 0; n--) {
      const m = messages[n];
      if (m?.kind === "assistant_text" && !m.parent) return m;
    }
    return null;
  });

  /** Every passage the person's messages quoted, with what they said to it: Needs you cards show these as answered. */
  readonly answered = $derived(this.#messages.flatMap((m) => (m.kind === "user_text" ? quotedAnswers(m.text) : [])));

  /** The person's own words after each answer of the agent, up to its next one: they answer its Needs you cards in turn. */
  readonly typedAfter = $derived.by(() => {
    const messages = this.#messages;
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
  readonly lastError = $derived.by(() => {
    const entry = this.shown.at(-1);
    return entry?.kind === "message" && entry.message.kind === "error" && !isInterrupt(entry.message)
      ? entry
      : undefined;
  });

  /** Why the session failed, when its transcript does not end with that error itself. */
  readonly failure = $derived.by(() => {
    const { status } = this.#props;
    return status?.state === "failed" && !this.lastError ? status.message : null;
  });
}
