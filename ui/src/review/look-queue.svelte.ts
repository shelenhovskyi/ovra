// The tasks to look at (`look-list.ts`) over the window's stores, and the
// Look window walking them (owner, 2026-12-08): one per transport, read by
// the task list's eye, the Needs you list, the card at the end of a task's
// conversation and the window itself. Which rounds kept on their own the
// person saw is kept in localStorage `ovra.looked`, so a restart keeps it.

import { SvelteSet } from "svelte/reactivity";
import { type AgentSessions, agentSessions } from "../agents/sessions.svelte";
import { unowned } from "../kit/unowned.svelte";
import type { SessionId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { type LiveNeeds, liveNeeds } from "../needs/live.svelte";
import { type LookEntry, type LookKind, lookList } from "./look-list";

const KEY = "ovra.looked";
/** Rounds remembered at most; the oldest go first. */
const KEEP = 300;

/** The Look window: the tasks it walks, as they were when it opened, and the one on screen. */
export type Looking = { order: SessionId[]; at: number };

export class LookQueue {
  readonly #sessions: AgentSessions;
  readonly #needs: LiveNeeds;
  readonly #seen: SvelteSet<string>;

  /** What waits to be looked at, tasks that wait for Keep first. */
  readonly list: LookEntry[] = $derived.by(() =>
    lookList({
      needs: this.#needs.list,
      reviews: this.#sessions.reviews.values(),
      leadOf: (session) => this.leadOf(session),
      hidden: this.#sessions.closed,
      seen: this.#seen,
      // Read when anything else changes: an old kept task leaves then, no clock needed.
      now: Date.now(),
    }),
  );

  /** The Look window; null while it is closed. */
  looking = $state<Looking | null>(null);

  constructor(
    sessions: AgentSessions,
    needs: LiveNeeds,
    private readonly storage: Storage | null = typeof localStorage === "undefined" ? null : localStorage,
  ) {
    this.#sessions = sessions;
    this.#needs = needs;
    this.#seen = new SvelteSet(this.#load());
    if (typeof window !== "undefined")
      window.addEventListener("storage", (event) => {
        if (event.key !== KEY) return;
        for (const key of this.#load()) this.#seen.add(key);
      });
  }

  /** The task a part belongs to: its lead; any other session is its own. */
  leadOf(session: SessionId): SessionId {
    const role = this.#sessions.roles.get(session);
    return role?.kind === "worker" && role.coordinator ? role.coordinator : session;
  }

  /** What of `lead`'s task waits to be looked at; null when nothing does. */
  kindOf(lead: SessionId): LookKind | null {
    return this.list.find((e) => e.lead === lead)?.kind ?? null;
  }

  /** The task on screen in the Look window. */
  get current(): SessionId | null {
    return this.looking?.order[this.looking.at] ?? null;
  }

  /**
   * Opens the Look window on `session`'s task; ‹ › then go through the rest of
   * the list. A part (from its own conversation) is looked at alone, so its
   * whole task is not counted twice.
   */
  look(session: SessionId): void {
    const order = this.leadOf(session) === session ? this.list.map((e) => e.lead) : [session];
    if (!order.includes(session)) order.unshift(session);
    this.looking = { order, at: order.indexOf(session) };
    this.saw(this.leadOf(session));
  }

  /** Opens it on the first task of the list ("Look at all"); false when nothing waits. */
  lookAll(): boolean {
    const first = this.list[0];
    if (!first) return false;
    this.look(first.lead);
    return true;
  }

  /** Goes to the next (1) or previous (-1) task; false at either end. */
  step(by: 1 | -1): boolean {
    const now = this.looking;
    if (!now) return false;
    const at = now.at + by;
    const lead = now.order[at];
    if (lead === undefined) return false;
    this.looking = { ...now, at };
    this.saw(lead);
    return true;
  }

  /**
   * After a decision on `decided`: the next task that still waits, else the
   * window closes. A decision ends after its press, and the window may show
   * another task by then (the person closed it and looked at the next one):
   * only the task it was made on moves the window on.
   */
  next(decided: SessionId): void {
    const now = this.looking;
    if (!now || this.current !== decided) return;
    const waiting = new Set(this.list.map((e) => e.lead));
    const at = now.order.findIndex((lead, i) => i > now.at && waiting.has(lead));
    if (at < 0) this.close();
    else {
      this.looking = { ...now, at };
      this.saw(now.order[at] as SessionId);
    }
  }

  close(): void {
    this.looking = null;
  }

  /** Closes the window if it still shows `task`: for what ends after a press on it, as [`next`]. */
  closeOn(task: SessionId): void {
    if (this.current === task) this.close();
  }

  /** The person saw `lead`'s task: a round Ovra kept on its own leaves the list. */
  saw(lead: SessionId): void {
    const entry = this.list.find((e) => e.lead === lead);
    if (entry?.kind !== "kept") return;
    for (const round of entry.rounds) this.#seen.add(round);
    this.#save();
  }

  #load(): string[] {
    try {
      const value: unknown = JSON.parse(this.storage?.getItem(KEY) ?? "[]");
      return Array.isArray(value) ? value.filter((v): v is string => typeof v === "string") : [];
    } catch {
      return [];
    }
  }

  #save(): void {
    try {
      this.storage?.setItem(KEY, JSON.stringify([...this.#seen].slice(-KEEP)));
    } catch {
      // A full or closed storage forgets what was seen at the next start: nothing worse.
    }
  }
}

const instances = new WeakMap<Transport, LookQueue>();

export function lookQueue(transport: Transport): LookQueue {
  let queue = instances.get(transport);
  if (!queue) {
    queue = unowned(() => new LookQueue(agentSessions(transport), liveNeeds(transport)));
    instances.set(transport, queue);
  }
  return queue;
}
