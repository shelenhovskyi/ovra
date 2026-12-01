import { describe, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import type { CoordinatorEntry } from "../lib/protocol";
import type { Need } from "../needs/queue";
import { CoordinatorThreads, rowStatus, startedBy } from "./thread.svelte";
import { awayWords, waits } from "./waits";

const settle = () => new Promise((resolve) => setImmediate(resolve));

describe("the Coordinator conversation", () => {
  it("words the row: unread replies first, then a kept draft", () => {
    expect([rowStatus(0, ""), rowStatus(0, " x "), rowStatus(1, "x"), rowStatus(2, "")]).toEqual([
      { text: "Tell it what to do", fresh: false },
      { text: "Draft kept", fresh: false },
      { text: "1 new reply", fresh: true },
      { text: "2 new replies", fresh: true },
    ]);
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
    expect([threads.entries("p1").length, threads.unread("p1"), threads.status("p1").text]).toEqual([
      2,
      1,
      "1 new reply",
    ]);

    await threads.read("p1");
    expect([threads.unread("p1"), core.sent("coordinator.read")]).toHaveLength(2);
    threads.onScreen = "p1";
    core.say("p1", { kind: "started", reply_to: 1, task: "t1", session: "s1" });
    await settle();
    expect([threads.entries("p1").length, threads.unread("p1"), core.sent("coordinator.read").length]).toEqual([
      3, 0, 2,
    ]);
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
    expect(rows.map((r) => [r.need.lead, r.word, r.verb])).toEqual([
      ["a", "Wants approval", "Look"],
      ["b", "Check failed", "Look"],
    ]);
    expect([awayWords(60_000), awayWords(40 * 60_000)]).toEqual([null, "While you were away (40 minutes)."]);
  });
});
