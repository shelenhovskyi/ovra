import { afterEach, beforeEach, expect, test } from "vitest";
import type { CoreEvent, Request } from "../../lib/protocol";
import type { Transport } from "../../lib/transport";
import { handleShowTerminal } from "../../terminal/open-in";
import { TestRuns, testKey } from "./runs.svelte";

const t = (name: string, ...scopes: string[]) => ({ name, scopes, line: 1 });

class Fake {
  calls: Request[] = [];
  output = "";
  private listeners = new Set<(event: CoreEvent) => void>();
  private next = 1;
  async call(request: Request): Promise<unknown> {
    this.calls.push(request);
    if (request.method === "terminals.open") return { type: "terminals.opened", data: { id: `t${this.next++}` } };
    if (request.method === "terminals.scrollback")
      return { type: "terminals.scrollback", data: { data: this.output, seq: 1 } };
    return { type: "ok", data: null };
  }
  onEvent(listener: (event: CoreEvent) => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }
  exit(id: string, code: number | null): void {
    for (const listener of this.listeners) listener({ type: "terminals.exited", data: { id, code } });
  }
}

let shown: string[] = [];
let stop = () => {};
beforeEach(() => {
  shown = [];
  stop = handleShowTerminal((_id, title) => {
    shown.push(title);
    return true;
  });
});
afterEach(() => stop());

async function settled(): Promise<void> {
  for (let i = 0; i < 5; i++) await Promise.resolve();
}

test("a test runs in a shown terminal and its exit code marks it; Fix sends its output once", async () => {
  const core = new Fake();
  const runs = new TestRuns(core as unknown as Transport);
  const test_ = t("adds", "tests");
  const command = { cwd: "crates/core", run: ["cargo", "test", "-p", "core", "tests::adds", "--", "--exact"] };
  expect(await runs.run("p1", "src/a.rs", { test: test_ }, command)).toBe(true);
  expect(core.calls[0]).toEqual({
    method: "terminals.open",
    params: { project: "p1", size: { cols: 100, rows: 30 }, run: command.run, cwd: "crates/core" },
  });
  expect(shown).toEqual(["cargo test -p core tests::adds -- --exact"]);
  expect(runs.result("p1", "src/a.rs", testKey(test_))?.mark).toBe("running");
  core.output = "\x1b[31mtest tests::adds ... FAILED\x1b[0m\r\n";
  core.exit("t1", 101);
  await settled();
  expect(runs.result("p1", "src/a.rs", testKey(test_))).toMatchObject({
    mark: "failed",
    output: "test tests::adds ... FAILED",
  });
  await runs.fix("p1", "src/a.rs", test_);
  await runs.fix("p1", "src/a.rs", test_);
  const sent = core.calls.filter((c) => c.method === "coordinator.send");
  expect(sent).toEqual([
    {
      method: "coordinator.send",
      params: {
        project: "p1",
        text: "Fix the failing test `tests > adds` in `src/a.rs`.",
        context: [
          { kind: "terminal", title: "cargo test -p core tests::adds -- --exact", text: "test tests::adds ... FAILED" },
        ],
      },
    },
  ]);
});

test("a file run marks the file and the tests whose results it printed; a closed tab clears", async () => {
  const core = new Fake();
  const runs = new TestRuns(core as unknown as Transport);
  const first = t("TestA");
  const tests = [first, t("TestB"), t("TestC")];
  await runs.run("p1", "a_test.go", { file: true, tests }, { cwd: "", run: ["go", "test", "."] });
  core.output = "--- PASS: TestA (0.00s)\n--- FAIL: TestB (0.00s)\nFAIL\n";
  core.exit("t1", 1);
  await settled();
  const mark = (key: string) => runs.result("p1", "a_test.go", key)?.mark;
  expect([mark(""), mark("TestA"), mark("TestB"), mark("TestC")]).toEqual(["failed", "passed", "failed", undefined]);
  await runs.run("p1", "a_test.go", { test: first }, { cwd: "", run: ["go", "test", "."] });
  core.exit("t2", null);
  await settled();
  expect(mark("TestA")).toBeUndefined();
});

test("a run nobody here could see is closed at once and its mark says why", async () => {
  stop();
  const core = new Fake();
  const runs = new TestRuns(core as unknown as Transport);
  expect(await runs.run("p1", "a_test.go", { test: t("TestA") }, { cwd: "", run: ["go", "test", "."] })).toBe(false);
  expect(core.calls.map((c) => c.method)).toEqual(["terminals.open", "terminals.close"]);
  expect(runs.result("p1", "a_test.go", "TestA")).toMatchObject({
    mark: "not_run",
    output: "Open this project's window to run its tests.",
  });
});
