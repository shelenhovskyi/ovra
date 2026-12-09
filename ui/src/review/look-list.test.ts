import { describe, expect, it } from "vitest";
import type { ReviewItem, ShotInfo } from "../lib/protocol";
import type { Need } from "../needs/queue";
import { donePoints, KEPT_FOR_MS, lookList, pointLead, seenKey, shotPair } from "./look-list";

const NOW = 1_000_000_000_000;

function item(id: string, session: string, more: Partial<ReviewItem> = {}): ReviewItem {
  return { id, session, project: "p1", state: "open", files: [], ready_ms: NOW - 1000, ...more } as ReviewItem;
}

function waits(review: ReviewItem, lead = review.session): Need {
  return {
    what: "review",
    review,
    key: `review ${review.id}`,
    kind: "review",
    lead,
    session: review.session,
    task: null,
    since: review.ready_ms ?? null,
  };
}

describe("the work to look at", () => {
  const source = (needs: Need[], reviews: ReviewItem[], seen: string[] = []) =>
    lookList({
      needs,
      reviews,
      leadOf: (s) => (s === "part" ? "lead" : s),
      hidden: new Set(["closed"]),
      seen: new Set(seen),
      now: NOW,
    });

  it("lists what waits for Keep first, once per task, then what Ovra kept on its own, newest first", () => {
    const a = item("r1", "s1");
    const part = item("r2", "part");
    const lead = item("r3", "lead");
    const old = item("k1", "s2", { state: "approved", auto_kept: true, ready_ms: NOW - 60_000 });
    const fresh = item("k2", "s3", { state: "approved", auto_kept: true, ready_ms: NOW - 1000 });
    const list = source([waits(a), waits(part, "lead"), waits(lead)], [old, fresh, a]);
    expect(list.map((e) => `${e.kind} ${e.lead}`)).toEqual(["waits s1", "waits lead", "kept s3", "kept s2"]);
  });

  it("leaves out kept work that was seen, is old, was kept by the person, or whose task was closed", () => {
    const seen = item("k1", "s1", { state: "approved", auto_kept: true });
    const old = item("k2", "s2", { state: "approved", auto_kept: true, ready_ms: NOW - KEPT_FOR_MS - 1 });
    const own = item("k3", "s3", { state: "approved" });
    const closed = item("k4", "closed", { state: "approved", auto_kept: true });
    const undone = item("k5", "s5", { state: "open", auto_kept: true });
    expect(source([], [seen, old, own, closed, undone], [seenKey(seen)])).toEqual([]);
    // A new round of the same task is new to look at.
    const again = { ...seen, ready_ms: NOW };
    expect(source([], [again], [seenKey(seen)]).map((e) => e.lead)).toEqual(["s1"]);
  });

  it("splits sentences in any script and finds a point's short lead", () => {
    expect(donePoints("Flutter 3.50.2 σε όλα τα αρχεία. Ελάχιστες εξαρτήσεις αναβαθμίστηκαν.")).toEqual([
      "Flutter 3.50.2 σε όλα τα αρχεία.",
      "Ελάχιστες εξαρτήσεις αναβαθμίστηκαν.",
    ]);
    expect(pointLead("Εξαρτήσεις: freezed ^4.0.3, pdfrx ^2.13.1")).toEqual({
      lead: "Εξαρτήσεις",
      rest: "freezed ^4.0.3, pdfrx ^2.13.1",
    });
    expect(pointLead("**iOS:** Podfile.lock ενημερώθηκε")).toEqual({ lead: "iOS", rest: "Podfile.lock ενημερώθηκε" });
    expect(pointLead("Run `a: b` first")).toBeNull();
    expect(pointLead("See https://x.dev for more")).toBeNull();
  });

  it("says what was done as the agent's own list, else its sentences, at most four", () => {
    expect(donePoints("Added a chart.\n\n- Shows 12 weeks\n- Marks the goal\n* Lists weigh-ins")).toEqual([
      "Shows 12 weeks",
      "Marks the goal",
      "Lists weigh-ins",
    ]);
    expect(donePoints("Added a chart. It marks the goal. Tests pass (`npm test`). One. Two.")).toEqual([
      "Added a chart.",
      "It marks the goal.",
      "Tests pass (`npm test`).",
      "One.",
    ]);
    expect(donePoints(null)).toEqual([]);
    // The review's own summary, when it is a list, gives the points.
    expect(donePoints("Shows 12 weeks - Marks the goal", "- Shows 12 weeks\n- Marks the goal")).toEqual([
      "Shows 12 weeks",
      "Marks the goal",
    ]);
  });

  it("shows the first picture as before and the last as after; one alone is the after", () => {
    const shot = (id: number) => ({ id, url: "", title: "" }) as ShotInfo;
    expect(shotPair([shot(1), shot(2), shot(3)])).toEqual({ before: shot(1), after: shot(3) });
    expect(shotPair([shot(4)])).toEqual({ before: null, after: shot(4) });
    expect(shotPair([])).toEqual({ before: null, after: null });
  });
});
