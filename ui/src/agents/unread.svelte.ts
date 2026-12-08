// Replies the person has not seen yet, per agent session: the task row's dot
// in the list and the "New" line in its conversation (the Coordinator's own
// count is the core's, `coordinator/thread.svelte.ts`). A reply is a turn
// that ended while the conversation was not on screen. Kept in localStorage
// `ovra.unread`, so a restart keeps it and other windows follow.

import { SvelteMap } from "svelte/reactivity";
import type { CoreEvent, SessionId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { personOnlyDelivery } from "./steps";

const KEY = "ovra.unread";
/** Sessions kept at most; the ones read longest ago go first. */
const KEEP = 300;

/** `seen`: how many of its messages the person has seen; `replies`: turns that ended after them. */
export type Mark = { seen: number; replies: number };

export class UnreadReplies {
  readonly #marks = new SvelteMap<SessionId, Mark>();
  /** Sessions without a mark: the messages before the first one this window saw off screen are not news. */
  readonly #from = new Map<SessionId, number>();
  /** Sessions whose agent wrote since their last turn ended: a turn that says nothing is no reply. */
  readonly #spoke = new Set<SessionId>();
  /** Conversations on screen now, by how many places show each. */
  readonly #shown = new Map<SessionId, number>();

  /**
   * Whether the person looks at the window: a reply that comes while it is behind another app or
   * hidden stays unread, though its conversation is open, and "New" goes above it on return.
   */
  looking = $state(true);

  constructor(
    transport: Transport | null,
    private readonly storage: Storage | null = typeof localStorage === "undefined" ? null : localStorage,
  ) {
    this.#load();
    transport?.onEvent((event) => this.apply(event));
    if (typeof window !== "undefined") {
      window.addEventListener("storage", (event) => {
        if (event.key === KEY) this.#load();
      });
      window.addEventListener("blur", () => (this.looking = false));
      window.addEventListener("focus", () => (this.looking = document.visibilityState !== "hidden"));
      document.addEventListener("visibilitychange", () => (this.looking = document.visibilityState !== "hidden"));
    }
  }

  /** Replies to `session` the person has not seen. */
  replies(session: SessionId): number {
    return this.#marks.get(session)?.replies ?? 0;
  }

  /** How many of `session`'s messages the person had seen; undefined when nothing is known. */
  seen(session: SessionId): number | undefined {
    return this.#marks.get(session)?.seen;
  }

  /** `session`'s conversation is on screen: what comes is seen. Returns what to call when it goes. */
  show(session: SessionId): () => void {
    this.#shown.set(session, (this.#shown.get(session) ?? 0) + 1);
    return () => {
      const left = (this.#shown.get(session) ?? 1) - 1;
      if (left > 0) this.#shown.set(session, left);
      else this.#shown.delete(session);
    };
  }

  /** The person saw `count` messages of `session`. */
  read(session: SessionId, count: number): void {
    this.#from.delete(session);
    const mark = this.#marks.get(session);
    if (mark && mark.seen === count && mark.replies === 0) return;
    this.#set(session, { seen: count, replies: 0 });
  }

  apply(event: CoreEvent): void {
    if (event.type !== "agents.message") return;
    const { session, message, seq } = event.data;
    if (this.#shown.has(session) && this.looking) {
      this.read(session, seq);
      return;
    }
    const mark = this.#marks.get(session);
    // The person's own answer reaches the lead through the board: theirs too.
    const own =
      message.kind === "user_text" &&
      (message.from === "person" || (message.from === "ovra" && personOnlyDelivery(message.text)));
    if (own) {
      // The person wrote it (from Needs you, a phone): what came before it is not news.
      this.#from.set(session, seq);
      if (mark && mark.replies === 0) this.#set(session, { seen: seq, replies: 0 });
      return;
    }
    if (!this.#from.has(session)) this.#from.set(session, seq - 1);
    if (message.kind === "assistant_text") this.#spoke.add(session);
    if (message.kind !== "turn_end" || !this.#spoke.delete(session)) return;
    const seen = mark?.seen ?? this.#from.get(session) ?? seq - 1;
    this.#set(session, { seen, replies: (mark?.replies ?? 0) + 1 });
  }

  #set(session: SessionId, mark: Mark): void {
    // The newest last: the oldest are the first to go.
    this.#marks.delete(session);
    this.#marks.set(session, mark);
    while (this.#marks.size > KEEP) {
      const oldest = this.#marks.keys().next().value;
      if (oldest === undefined) break;
      this.#marks.delete(oldest);
    }
    this.#save();
  }

  #load(): void {
    let saved: Record<string, Mark> = {};
    try {
      saved = JSON.parse(this.storage?.getItem(KEY) ?? "{}") as Record<string, Mark>;
    } catch {
      // Unreadable: nothing is known.
    }
    this.#marks.clear();
    for (const [session, mark] of Object.entries(saved)) {
      if (typeof mark?.seen === "number" && typeof mark.replies === "number") this.#marks.set(session, mark);
    }
  }

  #save(): void {
    try {
      this.storage?.setItem(KEY, JSON.stringify(Object.fromEntries(this.#marks)));
    } catch {
      // Storage full or off: the marks last until the window closes.
    }
  }
}

const instances = new WeakMap<Transport, UnreadReplies>();

export function unreadReplies(transport: Transport): UnreadReplies {
  let unread = instances.get(transport);
  if (!unread) {
    unread = new UnreadReplies(transport);
    instances.set(transport, unread);
  }
  return unread;
}

/** The "N new replies" words of a row's tooltip; empty for none. */
export function repliesWords(count: number): string {
  if (count <= 0) return "";
  return count === 1 ? "1 new reply" : `${count} new replies`;
}
