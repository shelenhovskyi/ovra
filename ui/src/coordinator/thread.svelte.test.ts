import { describe, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import type { CoordinatorEntry } from "../lib/protocol";
import newsCases from "../lib/protocol/coordinator-news.json";
import type { Need } from "../needs/queue";
import { CoordinatorThreads, Drafts, firstUnread, openProposals, rowStatus, startedBy } from "./thread.svelte";
import { awayWords, waits } from "./waits";

const settle = () => new Promise((resolve) => setImmediate(resolve));

describe("the Coordinator conversation", () => {
  it("words the row: a kept draft; unread replies are a count for the dot, never words", () => {
    expect([rowStatus(0, ""), rowStatus(0, " x "), rowStatus(1, "x"), rowStatus(2, "")]).toEqual([
      { text: "", fresh: false, replies: 0 },
      { text: "Draft kept", fresh: false, replies: 0 },
      { text: "Draft kept", fresh: false, replies: 1 },
      { text: "", fresh: false, replies: 2 },
    ]);
  });

  it("says a proposed task waits to start until Start or Not now settles it", () => {
    const entries: CoordinatorEntry[] = [
      { id: 1, at_ms: 0, kind: "you", text: "Fix the login" },
      { id: 2, at_ms: 1, kind: "proposed", reply_to: 1 },
      { id: 3, at_ms: 2, kind: "you", text: "Add dark mode" },
      { id: 4, at_ms: 3, kind: "proposed", reply_to: 3 },
      { id: 5, at_ms: 4, kind: "not_started", reply_to: 3, message: "Not started: you said not now." },
    ];
    expect(openProposals(entries)).toEqual([{ reply_to: 1, text: "Fix the login" }]);
    expect(rowStatus(0, "x", 1)).toEqual({ text: "Waits to start", fresh: true, replies: 0 });
    expect(rowStatus(1, "", 1)).toEqual({ text: "Waits to start", fresh: true, replies: 1 });
  });

  it("says the Coordinator works while it answers, over a kept draft, under a task that waits", () => {
    expect(rowStatus(0, "x", 0, true)).toEqual({ text: "Working", fresh: false, replies: 0 });
    expect(rowStatus(0, "", 1, true).text).toBe("Waits to start");
  });

  it("finds the person's line that started a task", () => {
    const entries: CoordinatorEntry[] = [
      { id: 1, at_ms: 0, kind: "you", text: "Fix it" },
      { id: 2, at_ms: 0, kind: "started", reply_to: 1, task: "t1", session: "s1" },
    ];
    expect(startedBy(entries, "s1")?.id).toBe(1);
    expect(startedBy(entries, "s2")).toBeNull();
  });

  it("loads, follows new lines, and reads them at once while the page is on screen", async () => {
    const core = new FakeAgentCore();
    core.say("p1", { kind: "you", text: "Fix it" });
    core.say("p1", { kind: "not_started", reply_to: 1, message: "Claude is signed out" });
    const threads = new CoordinatorThreads(core);
    threads.watch("p1");
    await settle();
    expect([threads.entries("p1").length, threads.unread("p1"), threads.status("p1").replies]).toEqual([2, 1, 1]);

    await threads.read("p1");
    expect([threads.unread("p1"), core.sent("coordinator.read")]).toHaveLength(2);
    threads.onScreen = "p1";
    core.say("p1", { kind: "reply", reply_to: 1, text: "Signed in again, starting it." });
    await settle();
    expect([threads.entries("p1").length, threads.unread("p1"), core.sent("coordinator.read").length]).toEqual([
      3, 0, 2,
    ]);
  });

  it("keeps a line unread while the window is behind another app, though the page is open", async () => {
    const core = new FakeAgentCore();
    const threads = new CoordinatorThreads(core);
    threads.watch("p1");
    await settle();
    threads.onScreen = "p1";
    window.dispatchEvent(new Event("blur"));
    core.say("p1", { kind: "reply", reply_to: 0, text: "Done." });
    await settle();
    expect([threads.looking, threads.unread("p1"), core.sent("coordinator.read").length]).toEqual([false, 1, 0]);
    window.dispatchEvent(new Event("focus"));
    expect(threads.looking).toBe(true);
  });

  it("shows a streamed answer's first words at once and the rest at most every 100 ms, until its line comes", async () => {
    const core = new FakeAgentCore();
    const you = core.say("p1", { kind: "you", text: "Which branch?" });
    const log = core.coordinator.get("p1");
    if (log) log.answering = [you.id];
    const threads = new CoordinatorThreads(core);
    threads.watch("p1");
    await settle();
    vi.useFakeTimers();
    try {
      const partial = (text: string) =>
        core.emit({ type: "coordinator.partial", data: { project: "p1", reply_to: you.id, text } });
      partial("On");
      expect(threads.partial("p1")?.text).toBe("On");
      partial("On ma");
      partial("On main");
      expect(threads.partial("p1")?.text).toBe("On");
      vi.advanceTimersByTime(100);
      expect(threads.partial("p1")?.text).toBe("On main");
      // The answer ends it: a delta still waiting never brings it back.
      partial("On main, 2");
      core.say("p1", { kind: "reply", reply_to: you.id, text: "On main, 2 ahead." });
      vi.advanceTimersByTime(100);
      expect(threads.partial("p1")).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("adds the words each streamed event brings to the answer so far, and skips one it cannot place", async () => {
    const core = new FakeAgentCore();
    const you = core.say("p1", { kind: "you", text: "Which branch?" });
    const log = core.coordinator.get("p1");
    if (log) log.answering = [you.id];
    const threads = new CoordinatorThreads(core);
    threads.watch("p1");
    await settle();
    vi.useFakeTimers();
    try {
      const partial = (text: string, at?: number) =>
        core.emit({ type: "coordinator.partial", data: { project: "p1", reply_to: you.id, text, at } });
      // Came in midway: nothing to add the words to.
      partial(" main", 2);
      expect(threads.partial("p1")).toBeNull();
      partial("On 🙂");
      partial(" main", 5);
      partial(", 2", 10);
      vi.advanceTimersByTime(100);
      expect(threads.partial("p1")?.text).toBe("On 🙂 main, 2");
      // Cut before its end: the whole answer again.
      partial("On 🙂");
      vi.advanceTimersByTime(100);
      expect(threads.partial("p1")?.text).toBe("On 🙂");
    } finally {
      vi.useRealTimers();
    }
  });

  it("lists each waiting task once, with the word of what waits first", () => {
    const need = (lead: string, kind: Need["kind"], what: string) => ({ lead, kind, what }) as unknown as Need;
    const rows = waits(
      [
        need("a", "approval", "tool"),
        need("a", "review", "review"),
        need("b", "failed", "check"),
        need("c", "question", "question"),
      ],
      (lead) => lead !== "c",
    );
    expect(rows.map((r) => [r.need.lead, r.word])).toEqual([
      ["a", "Wants approval"],
      ["b", "Check failed"],
    ]);
    expect([awayWords(60_000), awayWords(40 * 60_000), awayWords(71 * 60_000), awayWords(9 * 3_600_000)]).toEqual([
      null,
      "40 min",
      "1 h 11 min",
      "9 h",
    ]);
  });
});

describe("Coordinator drafts", () => {
  it("survive a reload, and an emptied box forgets its draft", () => {
    const kept = new Map<string, string>();
    const store = {
      getItem: (k: string) => kept.get(k) ?? null,
      setItem: (k: string, v: string) => void kept.set(k, v),
    } as unknown as Storage;
    const first = new Drafts(store);
    first.set("p1", "Rate-limit the public API");
    first.set("p2", "");
    const again = new Drafts(store);
    expect([...again]).toEqual([["p1", "Rate-limit the public API"]]);
    again.set("p1", "");
    expect([...new Drafts(store)]).toEqual([]);
    expect(rowStatus(0, new Drafts(store).get("p1") ?? "").text).toBe("");
  });

  it("keep a task's reply under their own key, and a sent reply forgets it", () => {
    const kept = new Map<string, string>();
    const store = {
      getItem: (k: string) => kept.get(k) ?? null,
      setItem: (k: string, v: string) => void kept.set(k, v),
    } as unknown as Storage;
    const replies = new Drafts(store, "ovra.task.drafts");
    replies.set("s1", "make sure the button is");
    expect([...new Drafts(store, "ovra.task.drafts")]).toEqual([["s1", "make sure the button is"]]);
    expect([...new Drafts(store)]).toEqual([]);
    replies.delete("s1");
    expect([...new Drafts(store, "ovra.task.drafts")]).toEqual([]);
  });
});

describe("the Coordinator's New line", () => {
  it("goes above the first unread line the core counts, past the person's own and quiet ones", () => {
    const entries: CoordinatorEntry[] = [
      { id: 1, at_ms: 0, kind: "you", text: "Fix it" },
      { id: 2, at_ms: 1, kind: "reply", reply_to: 1, text: "Done" },
      { id: 3, at_ms: 2, kind: "remembered", note: 1, text: "x" },
      { id: 4, at_ms: 3, kind: "reply", reply_to: 1, text: "More" },
      { id: 5, at_ms: 4, kind: "report", items: [] },
    ];
    expect([firstUnread(entries, 0), firstUnread(entries, 1), firstUnread(entries, 2)]).toEqual([null, 4, 2]);
  });

  it("stands over the line that came only when it is news, for every kind of line", () => {
    const read: CoordinatorEntry[] = [
      { id: 1, at_ms: 0, kind: "you", text: "Fix it" },
      { id: 2, at_ms: 1, kind: "reply", reply_to: 1, text: "Done" },
    ];
    for (const { said, news } of newsCases.cases) {
      const entries = [...read, { id: 3, at_ms: 2, ...said } as CoordinatorEntry];
      expect(firstUnread(entries, news ? 1 : 0), said.kind).toBe(news ? 3 : null);
    }
  });
});
