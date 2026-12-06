import { describe, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import type { BoardEntry } from "../lib/protocol";
import { TaskBoards } from "./boards.svelte";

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
    core.emit({ type: "board.changed", data: { project: "p1", task: "t1", entry: note("b2", "two") } });
    await new Promise((resolve) => setImmediate(resolve));
    core.emit({ type: "board.changed", data: { project: "p1", task: "t1", entry: note("b2", "two") } });
    expect(boards.entries.get("t1")?.map((e) => e.id)).toEqual(["b1", "b2"]);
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
