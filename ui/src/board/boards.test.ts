import { describe, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import type { BoardEntry } from "../lib/protocol";
import { SKIP_UNDO_MS, TaskBoards } from "./boards.svelte";

const note = (id: string, text: string): BoardEntry => ({
  id,
  author: { kind: "coordinator" },
  body: { kind: "note", text },
});

describe("task boards", () => {
  it("keeps an entry that came while the board loaded, in board order, once", async () => {
    const core = new FakeAgentCore();
    core.boards.set("t1", [note("b1", "one")]);
    const boards = new TaskBoards(core);
    boards.watch("t1");
    core.emit({
      type: "board.changed",
      data: { project: "p1", task: "t1", entry: note("b2", "two"), open_for_person: [] },
    });
    await new Promise((resolve) => setImmediate(resolve));
    core.emit({
      type: "board.changed",
      data: { project: "p1", task: "t1", entry: note("b2", "two"), open_for_person: [] },
    });
    expect(boards.entries.get("t1")?.map((e) => e.id)).toEqual(["b1", "b2"]);
  });

  it("keeps what an event says waits over a list read before it, also when the list has the event's entry", async () => {
    const core = new FakeAgentCore();
    const ask: BoardEntry = {
      id: "b1",
      author: { kind: "coordinator" },
      body: { kind: "question", to: { kind: "person" }, text: "A?" },
    };
    core.boards.set("t1", [ask]);
    const boards = new TaskBoards(core);
    boards.watch("t1");
    expect(boards.listed("t1")).toBe(false);
    // The task was archived while its board loaded: the core no longer asks b1.
    core.emit({ type: "board.changed", data: { project: "p1", task: "t1", entry: ask, open_for_person: [] } });
    await new Promise((resolve) => setImmediate(resolve));
    expect(boards.openForPerson("t1")).toEqual([]);
    expect(boards.listed("t1")).toBe(true);
  });

  it("counts only questions for the person that nobody answered", async () => {
    const core = new FakeAgentCore();
    const lint = { kind: "worker", name: "lint" } as const;
    core.boards.set("t1", [
      { id: "b1", author: lint, body: { kind: "question", to: { kind: "person" }, text: "A?" } },
      { id: "b2", author: lint, body: { kind: "question", to: { kind: "coordinator" }, text: "B?" } },
      { id: "b3", author: lint, body: { kind: "question", to: { kind: "person" }, text: "C?" } },
      { id: "b4", author: { kind: "person" }, body: { kind: "answer", question: "b1", text: "yes" } },
    ]);
    const boards = new TaskBoards(core);
    boards.watch("t1");
    await new Promise((resolve) => setImmediate(resolve));
    expect(boards.openForPerson("t1").map((e) => e.id)).toEqual(["b3"]);
  });

  it("shows what the core lists as waiting, and an event's list replaces it", async () => {
    const core = new FakeAgentCore();
    const ask = (id: string): BoardEntry => ({
      id,
      author: { kind: "coordinator" },
      body: { kind: "question", to: { kind: "person" }, text: `${id}?` },
    });
    core.boards.set("t1", [ask("b1"), ask("b2")]);
    const boards = new TaskBoards(core);
    boards.watch("t1");
    await new Promise((resolve) => setImmediate(resolve));
    expect(boards.openForPerson("t1").map((e) => e.id)).toEqual(["b1", "b2"]);
    // The lead took b1 back: the core no longer lists it, whatever the window would have counted.
    const withdrawn: BoardEntry = {
      id: "b3",
      author: { kind: "coordinator" },
      body: { kind: "answer", question: "b1", text: "Withdrawn: done another way" },
    };
    core.emit({
      type: "board.changed",
      data: { project: "p1", task: "t1", entry: withdrawn, open_for_person: ["b2"] },
    });
    expect(boards.openForPerson("t1").map((e) => e.id)).toEqual(["b2"]);
  });

  it("takes a skipped question off at once and sends Skipped only once its Undo time is over", async () => {
    const core = new FakeAgentCore();
    const ask = (id: string, text: string): BoardEntry => ({
      id,
      author: { kind: "coordinator" },
      body: { kind: "question", to: { kind: "person" }, text },
    });
    core.boards.set("t1", [ask("b1", "A?"), ask("b2", "B?")]);
    const boards = new TaskBoards(core);
    boards.watch("t1");
    await new Promise((resolve) => setImmediate(resolve));
    vi.useFakeTimers();
    try {
      boards.skip("t1", "b1");
      boards.skip("t1", "b2");
      expect(boards.openForPerson("t1")).toEqual([]);
      expect(boards.skipped("t1").map((s) => s.text)).toEqual(["A?", "B?"]);
      // Undo brings one back, and nothing went to its asker.
      boards.undoSkip("b1");
      expect(boards.openForPerson("t1").map((e) => e.id)).toEqual(["b1"]);
      await vi.advanceTimersByTimeAsync(SKIP_UNDO_MS);
      expect(core.sent("board.answer").map((c) => c.params)).toEqual([{ task: "t1", question: "b2", text: "Skipped" }]);
      expect(boards.skipped()).toEqual([]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows parts that ask for the same settings as one request", async () => {
    const core = new FakeAgentCore();
    const site = (host: string) => ({ settings: [{ key: "site" as const, site: { host } }], must_answer: true });
    const ask = (id: string, name: string, host: string): BoardEntry => ({
      id,
      author: { kind: "worker", name },
      body: { kind: "question", to: { kind: "person" }, text: "Calls Apple.", ...site(host) },
    });
    core.boards.set("t1", [
      ask("b1", "button", "appleid.apple.com"),
      ask("b2", "server", "appleid.apple.com"),
      ask("b3", "server", "registry.npmjs.org"),
    ]);
    const boards = new TaskBoards(core);
    boards.watch("t1");
    await new Promise((resolve) => setImmediate(resolve));
    expect(boards.openForPerson("t1").map((e) => e.id)).toEqual(["b1", "b3"]);
  });

  it("shows each part's call Claude's check stopped on its own, however alike", async () => {
    const core = new FakeAgentCore();
    const once = [{ key: "once" as const, action: "git push --force", reason: "Force push" }];
    const ask = (id: string, name: string): BoardEntry => ({
      id,
      author: { kind: "worker", name },
      body: { kind: "question", to: { kind: "person" }, text: "Stopped.", settings: once, must_answer: true },
    });
    core.boards.set("t1", [ask("b1", "button"), ask("b2", "server")]);
    const boards = new TaskBoards(core);
    boards.watch("t1");
    await new Promise((resolve) => setImmediate(resolve));
    expect(boards.openForPerson("t1").map((e) => e.id)).toEqual(["b1", "b2"]);
  });
});
