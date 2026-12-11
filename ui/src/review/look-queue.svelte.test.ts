import { describe, expect, it } from "vitest";
import type { AgentSessions } from "../agents/sessions.svelte";
import type { ReviewItem } from "../lib/protocol";
import type { LiveNeeds } from "../needs/live.svelte";
import type { Need } from "../needs/queue";
import { LookQueue } from "./look-queue.svelte";

function item(id: string, session: string, more: Partial<ReviewItem> = {}): ReviewItem {
  return { id, session, project: "p1", state: "open", files: [], ready_ms: Date.now() - 1000, ...more } as ReviewItem;
}

function waits(review: ReviewItem): Need {
  return {
    what: "review",
    review,
    key: `review:${review.id}`,
    kind: "review",
    lead: review.session,
    session: review.session,
    task: null,
    since: review.ready_ms ?? null,
  } as Need;
}

function memory(): Storage {
  const data = new Map<string, string>();
  return {
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => void data.set(k, v),
  } as Storage;
}

function queue(needs: Need[], reviews: ReviewItem[], storage = memory()) {
  const state = $state({ needs, reviews });
  const sessions = {
    reviews: { values: () => state.reviews },
    roles: new Map([
      ["part2", { kind: "worker", coordinator: "lead" }],
      ["part1", { kind: "worker", coordinator: "lead" }],
    ]),
    closed: new Set(),
  } as unknown as AgentSessions;
  const live = {
    get list() {
      return state.needs;
    },
  } as unknown as LiveNeeds;
  return { q: new LookQueue(sessions, live, storage), state, storage };
}

const kept = (id: string, session: string) => item(id, session, { state: "approved", auto_kept: true });

describe("the Look window's walk", () => {
  it("goes through the list with the arrows and, after a decision, to the next task that still waits", () => {
    const { q, state } = queue([waits(item("r1", "a")), waits(item("r2", "b")), waits(item("r3", "c"))], []);
    q.look("b");
    expect(q.current).toBe("b");
    expect(q.step(-1)).toBe(true);
    expect(q.current).toBe("a");
    expect(q.step(-1)).toBe(false);
    // a was kept and b was answered elsewhere: Next skips b to c, then closes.
    state.needs = state.needs.filter((n) => n.lead === "c");
    q.next("a");
    expect(q.current).toBe("c");
    state.needs = [];
    q.next("c");
    expect(q.looking).toBeNull();
  });

  it("moves on only from the task a decision was made on", () => {
    const { q, state } = queue([waits(item("r1", "a")), waits(item("r2", "b")), waits(item("r3", "c"))], []);
    // a's Keep ends after the person went on to b: b stays on screen, and so does the window.
    q.look("b");
    state.needs = state.needs.filter((n) => n.lead !== "a");
    q.next("a");
    expect(q.current).toBe("b");
    q.closeOn("a");
    expect(q.current).toBe("b");
    q.closeOn("b");
    expect(q.looking).toBeNull();
  });

  it("looks at a part alone, and one look sees every part Ovra kept", () => {
    const storage = memory();
    const parts = [kept("k1", "part1"), kept("k2", "part2")];
    const { q } = queue([], parts, storage);
    expect(q.list.map((e) => e.lead)).toEqual(["lead"]);
    q.look("part2");
    expect(q.looking?.order).toEqual(["part2"]);
    expect(q.list).toEqual([]);
    // Another window (or a restart) remembers it.
    expect(queue([], parts, storage).q.list).toEqual([]);
  });

  it("remembers at most 300 rounds, the newest", () => {
    // 298 rounds seen earlier and 5 seen now: the three oldest go.
    const storage = memory();
    storage.setItem("ovra.looked", JSON.stringify(Array.from({ length: 298 }, (_, i) => `old${i}:0`)));
    const now = Array.from({ length: 5 }, (_, i) => kept(`k${i}`, `s${i}`));
    const { q } = queue([], now, storage);
    for (const each of now) q.saw(each.session);
    const saved: string[] = JSON.parse(storage.getItem("ovra.looked") ?? "[]");
    expect(saved).toHaveLength(300);
    expect(saved[0]).toBe("old3:0");
    expect(saved.at(-1)).toContain("k4");
  });
});
