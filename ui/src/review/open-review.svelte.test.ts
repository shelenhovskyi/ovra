import { describe, expect, it } from "vitest";
import { change, FakeReviewCore, review } from "../inbox/fake-review";
import { ReviewInbox } from "../inbox/reviews.svelte";
import type { AgentMessage, ReviewItem } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { keptWhere, OpenReview, openReview } from "./open-review.svelte";
import { ReviewReads } from "./read.svelte";
import { checksRun, isCheck, ranWords, reviewSummary } from "./summary";

async function open(items: ReviewItem[], transcript: AgentMessage[] = []) {
  const core = new FakeReviewCore();
  core.items = items;
  core.projects = [
    { id: "p1", name: "spark-api", root: "/a", last_opened_ms: null, trusted: false },
    { id: "p2", name: "spark-web", root: "/w", last_opened_ms: null, trusted: false },
  ];
  const inbox = new ReviewInbox(core);
  await inbox.show("p1");
  const task = new OpenReview(inbox, "s1", () => transcript, new ReviewReads());
  task.sawChanges();
  return { core, inbox, task };
}

describe("the open task's review", () => {
  it("is one object for every place that shows the task, closed when the last lets go", async () => {
    const { inbox, core } = await open([review("r1", { files: [change("a.ts")] })]);
    const dock = openReview(inbox, "s1");
    const side = openReview(inbox, "s1");
    expect(side).toBe(dock);
    // What one place asks for shows in the other: the readers and the line comments are the same.
    const readers = dock.readersFor(core);
    expect(side.readers).toBe(readers);
    dock.close();
    expect(side.readers).toBe(readers);
    side.close();
    expect(side.readers).toBeNull();
    // Opened again later, it is a new sitting.
    const again = openReview(inbox, "s1");
    expect(again).not.toBe(dock);
    again.close();
  });

  it("waits to keep while a part's line comment is unsent, counts it on the task's bar and sends it to that part", async () => {
    const { core, inbox } = await open([
      review("r1", { mode: "isolated", files: [change("a.ts")] }),
      review("r2", { session: "s2", mode: "isolated", files: [change("b.ts")] }),
    ]);
    const parts = () => [
      { session: "s1", name: "api", working: false },
      { session: "s2", name: "tests", working: false },
    ];
    const task = openReview(inbox, "s1", () => [], parts);
    const part = openReview(inbox, "s2");
    const item = inbox.items.find((i) => i.id === "r2");
    if (!item) throw new Error("no part item");
    part.comment(item, { path: "b.ts", line: 3, text: "Use the helper" });
    expect(task.unsent).toBe(1);
    expect(await task.keep()).toBe(false);
    expect(core.calls.some((c) => c.method === "review.approve")).toBe(false);
    // Ask for changes sends it to the part it is on; then Keep goes.
    expect(await task.ask("")).toBe(true);
    expect(core.calls.filter((c) => c.method === "review.comment").map((c) => c.params)).toEqual([
      { id: "r2", text: "", lines: [{ path: "b.ts", line: 3, text: "Use the helper" }] },
    ]);
    expect(task.unsent).toBe(0);
    // The ask form names whom it writes to: the part whose file is on screen, else the task.
    expect(task.askTo).toBe("To the task");
    task.step(1);
    task.step(1);
    expect(task.file?.file.path).toBe("b.ts");
    expect(task.askTo).toBe("To agent tests");
    task.close();
    part.close();
  });

  it("walks from the summary through the files and back, and marks the file in view read", async () => {
    const { task } = await open([review("r1", { files: [change("a.ts"), change("b.ts")] })]);
    expect(task.file).toBeNull();
    task.step(1);
    expect(task.file?.file.path).toBe("a.ts");
    task.toggleRead();
    task.step(1);
    expect(task.file?.file.path).toBe("b.ts");
    task.step(1);
    expect(task.file?.file.path).toBe("b.ts");
    task.step(-1);
    task.step(-1);
    expect(task.file).toBeNull();
    expect(task.read.size).toBe(1);
  });

  it("keeps at once and says where the changes are; Undo opens it again", async () => {
    const { core, task } = await open([review("r1")]);
    expect(await task.keep()).toBe(true);
    expect(core.sent("review.approve")[0]?.params).toMatchObject({ id: "r1", commit: null });
    expect(task.said).toBe("Kept. In your folder, not committed yet.");
    expect(keptWhere("main")).toBe("Kept. In your folder on main, not committed yet.");
    expect(task.undoable.map((i) => i.id)).toEqual(["r1"]);
    expect(await task.undo()).toBe(true);
    expect(task.open.map((i) => i.id)).toEqual(["r1"]);
    expect(task.said).toBeNull();
  });

  it("keeps without the changes on screen, and knows when the newest version was", async () => {
    const { core, inbox } = await open([]);
    core.items = [review("r1", { files: [change("a.ts")] })];
    await inbox.show("p1");
    const task = new OpenReview(inbox, "s1", () => [], new ReviewReads());
    expect(task.shown).toBe(false);
    task.sawChanges();
    expect(task.shown).toBe(true);
    // The agent changed the file again: the new version was not on screen yet.
    core.items = [review("r1", { files: [change("a.ts", { additions: 9 })] })];
    await inbox.show("p1");
    expect(task.shown).toBe(false);
    expect(await task.keep()).toBe(true);
    expect(core.sent("review.approve")).toHaveLength(1);
  });

  it("discards at once, with Undo, in the person's folder and in a copy alike", async () => {
    for (const mode of ["direct", "isolated"] as const) {
      const { task } = await open([review("r1", { mode })]);
      await task.discard();
      expect(task.said).toBe("Discarded. Undo is beside “Discarded” at the top.");
    }
  });

  it("sends Ask for changes with the line comments and leaves the person where they were", async () => {
    const { core, task } = await open([review("r1", { files: [change("a.ts")] })]);
    task.step(1);
    const item = task.items[0] as ReviewItem;
    task.comment(item, { path: "a.ts", line: 3, text: "Log the account id" });
    task.comment(item, { path: "a.ts", line: 4, text: "dropped" });
    task.uncomment(item, { path: "a.ts", line: 4, text: "" });
    expect(task.commentsOn(item, "a.ts")).toHaveLength(1);
    expect(await task.ask("  ")).toBe(true);
    expect(core.sent("review.comment")[0]?.params).toEqual({
      id: "r1",
      text: "",
      lines: [{ path: "a.ts", line: 3, text: "Log the account id" }],
    });
    expect(task.comments).toEqual([]);
    expect(task.file?.file.path).toBe("a.ts");
    expect(task.said).toBe("Sent to the agent.");
    expect(await task.ask("")).toBe(false);
  });

  it("asks the agent to fix a failed check with the lines that name what failed and its end", async () => {
    const failed = review("r1", { check: { state: "failed", command: "pnpm test" } });
    const { core, task } = await open([failed]);
    const filler = Array.from({ length: 60 }, (_, i) => `ok ${i}`);
    core.checkLogs.set("r1", ["\u001b[31mFAIL\u001b[0m a.test.ts", ...filler, "Tests: 1 failed"]);
    await task.fix();
    const tail = filler.slice(-39).join("\n");
    expect(core.sent("review.comment")[0]?.params.text).toBe(
      "The check `pnpm test` failed. Fix it, then run it again.\n\n" +
        `Its output (the lines that name what failed, then the end):\n\n\`\`\`\nFAIL a.test.ts\n…\n${tail}\nTests: 1 failed\n\`\`\``,
    );
  });

  it("keeps every repository together, or only the one in view when one needs its own decision", async () => {
    const repos = ["p1", "p2"];
    const items = [
      review("api", { project: "p1", task_repos: repos }),
      review("web", { project: "p2", task_repos: repos, files: [change("x.ts")] }),
    ];
    const both = await open(structuredClone(items));
    await both.task.load(both.core);
    expect(both.task.keepAllWaits).toBeNull();
    expect(both.task.keeps.map((i) => i.id)).toEqual(["api", "web"]);

    const guarded = structuredClone(items);
    (guarded[1] as ReviewItem).check = { state: "failed", command: "pnpm test" };
    const one = await open(guarded);
    await one.task.load(one.core);
    expect(one.task.keepAllWaits).toBe("The check failed in spark-web: keep each repository on its own.");
    one.task.show(one.task.list.files.find((f) => f.item.id === "web")?.key ?? null);
    expect(one.task.keeps.map((i) => i.id)).toEqual(["web"]);
    await one.task.keep();
    expect(one.task.said).toBe("Kept spark-web. 1 repository waits.");
  });

  it("keeps a copy's protected files only once seen and ticked; a folder's waits until seen", async () => {
    const copy = await open([
      review("r1", {
        mode: "isolated",
        fingerprint: "f1",
        files: [change(".claude/settings.json", { protected: true })],
      }),
    ]);
    const item = copy.task.items[0] as ReviewItem;
    expect(copy.task.protectedWaits(item)).toBe(true);
    const looks = copy.task.looksAt(item);
    expect(looks.tick(item, true)).toBe(false);
    looks.saw(item, item.files[0] as never, "f1");
    expect(looks.tick(item, true)).toBe(true);
    expect(copy.task.protectedWaits(item)).toBe(false);
    await copy.task.keep();
    expect(copy.core.sent("review.approve")[0]?.params).toMatchObject({ include_protected: true, fingerprint: "f1" });

    const folder = await open([review("r1", { files: [change(".mcp.json", { protected: true })] })]);
    expect(await folder.task.keep()).toBe(false);
    expect(folder.core.sent("review.approve")).toHaveLength(0);
  });
});

describe("the summary", () => {
  const run = (id: string, command: string): AgentMessage => ({
    kind: "tool_use",
    id,
    name: "Bash",
    input: {},
    call: { kind: "execute", command },
  });
  const result = (id: string, is_error: boolean): AgentMessage => ({
    kind: "tool_result",
    tool_use_id: id,
    output: "",
    is_error,
  });

  it("lists the check commands the agent ran with the result of their last run", () => {
    const messages = [
      run("1", "cargo test --workspace"),
      result("1", true),
      run("2", "ls src"),
      result("2", false),
      run("3", "pnpm --filter dashboard test"),
      run("4", "cargo test --workspace"),
      result("4", false),
    ];
    expect(checksRun(messages).map((c) => [c.command, c.text])).toEqual([
      ["pnpm --filter dashboard test", "Running"],
      ["cargo test --workspace", "Passed"],
    ]);
  });

  it("leaves out a failed command whose failure came from a step after its check", () => {
    const tidy = "python -m pytest -q 2>&1 | tail -15; d=$(mktemp -d); cd $d && python notes.py del 5; rm -rf $d";
    expect(checksRun([run("1", tidy), result("1", true)])).toEqual([]);
    expect(checksRun([run("1", tidy), result("1", false)]).map((c) => c.text)).toEqual(["Passed"]);
    expect(checksRun([run("1", "cd app && cargo test"), result("1", true)]).map((c) => c.text)).toEqual(["Failed"]);
  });

  it("gives every failed check row its output, the project's and the agent's own", async () => {
    // The whole class: a row that says Failed and offers no output leaves
    // the person asking why (owner, 2026-12-14).
    const states = ["passed", "failed", "running", "not_run", "asks"] as const;
    const items = states.map((state, i) =>
      review(`r${i}`, { session: `s${i}`, check: { state, command: `check ${state}`, detail: "exit code 2" } }),
    );
    const failing: AgentMessage = {
      kind: "tool_result",
      tool_use_id: "1",
      output: "test b ... FAILED",
      is_error: true,
    };
    const summary = reviewSummary(items, (s) => (s === "s0" ? [run("1", "cargo test"), failing] : []));
    const failed = summary.checks.filter((c) => c.result === "failed");
    expect(failed.map((c) => [c.command, c.output])).toEqual([
      ["check failed", { item: "r1" }],
      ["cargo test", { text: "test b ... FAILED" }],
    ]);
    const { core, task } = await open([items[1] as ReviewItem]);
    core.checkLogs.set("r1", ["\u001b[31mtest a ... FAILED\u001b[0m"]);
    expect(await Promise.all(failed.map((c) => task.checkOutput(c.output)))).toEqual([
      ["test a ... FAILED"],
      ["test b ... FAILED"],
    ]);
  });

  it("puts the project's check first and reads Done and Left from the agent's words", () => {
    const item = review("r1", {
      summary: "Done: tokens expire after 15 minutes\nChecked: tests\nLeft: set the secret",
      check: { state: "failed", command: "just test", detail: "2 tests", stale: true },
    });
    const summary = reviewSummary([item], () => [run("1", "just test"), result("1", false)]);
    expect(summary).toEqual({
      done: "Tokens expire after 15 minutes",
      checks: [
        {
          command: "just test",
          ran: "just test",
          about: null,
          result: "failed",
          text: "Failed: 2 tests, on earlier files",
          project: true,
          output: { item: "r1" },
        },
      ],
      checked: "Tests",
      left: "set the secret",
    });
    expect(reviewSummary([review("r2", { summary: "Renamed it." })], () => [])).toEqual({
      done: "Renamed it.",
      checks: [],
      checked: null,
      left: null,
    });
  });

  it("says when the project's check took far longer than usual", () => {
    const text = (took_secs: number, usual_secs: number) => {
      const check = { state: "passed" as const, command: "just test", slow: { took_secs, usual_secs } };
      return reviewSummary([review("r1", { check })], () => []).checks[0]?.text;
    };
    expect(text(125, 40)).toBe("Passed · 2 min, usually 40 s");
    expect(text(3900, 59)).toBe("Passed · 1 h 5 min, usually 59 s");
    expect(text(3600, 1800)).toBe("Passed · 1 h, usually 30 min");
  });

  it("counts a step as a check by its program, not by a word in a search", () => {
    expect(isCheck("cd app && CI=1 cargo test -p core")).toBe(true);
    expect(isCheck("xcodebuild -scheme Spark build")).toBe(true);
    expect(isCheck('grep -rn "func render" Modules | grep -v Tests | head -20')).toBe(false);
    expect(isCheck("ls src/tests")).toBe(false);
    expect(isCheck('pgrep -fl "xcodebuild" | head -5')).toBe(false);
    expect(isCheck("mkdir -p build && ls build")).toBe(false);
  });

  it("shows the project's check once when a split task's parts each ran it, the failing run first", () => {
    const parts = [
      review("r1", { session: "a", check: { state: "passed", command: "just test" } }),
      review("r2", { session: "b", check: { state: "failed", command: "just test", detail: "1 test" } }),
      review("r3", { session: "c", check: { state: "passed", command: "just test" } }),
    ];
    const { checks } = reviewSummary(parts, () => []);
    expect(checks.map((c) => [c.command, c.result])).toEqual([["just test", "failed"]]);
  });

  it("shows a check in the agent's words when it described the command", () => {
    const described: AgentMessage = {
      kind: "tool_use",
      id: "1",
      name: "Bash",
      input: { command: "UD=$(cat build/sim.udid) && xcodebuild test -scheme App", description: "run the app's tests" },
      call: { kind: "execute", command: "UD=$(cat build/sim.udid) && xcodebuild test -scheme App" },
    };
    expect(checksRun([described, result("1", false), run("2", "cargo test"), result("2", false)])).toEqual([
      expect.objectContaining({ about: "Run the app's tests", text: "Passed" }),
      expect.objectContaining({ command: "cargo test", about: null }),
    ]);
  });

  it("says what a check without a description ran, in a few words", () => {
    expect(ranWords('fvm flutter test test/a_test.dart 2>&1 | grep -E "Error" | head -20')).toBe("flutter test");
    expect(ranWords("cd app && CI=1 pnpm exec vitest run src/x")).toBe("vitest run");
    expect(ranWords("cargo test -p core")).toBe("cargo test");
    expect(ranWords("python3 -m pytest tests/")).toBe("pytest");
  });

  it("keeps the agent's long summary whole and splits sentences in any script", () => {
    const long = `Done: ${"Ενημερώθηκαν οι εξαρτήσεις για το νέο SDK. ".repeat(12).trim()}\nLeft: Μετάβαση χωριστά. Δεν ελέγχθηκε το iOS.`;
    const summary = reviewSummary([review("r1", { summary: long })], () => []);
    expect(summary.done?.endsWith("SDK.")).toBe(true);
    expect(summary.left).toBe("Μετάβαση χωριστά. Δεν ελέγχθηκε το iOS.");
  });

  it("falls back to the agent's last words when it wrote no summary lines", () => {
    const said: AgentMessage = { kind: "assistant_text", text: "Exported videos now keep sound.\n\nMore detail." };
    expect(reviewSummary([review("r3")], () => [said]).done).toBe("Exported videos now keep sound.");
  });

  it("reads each part's own transcript for its checks, and keeps the agent's words on checks above them", () => {
    const a = review("ra", { session: "w1", summary: "Done: added total()\nChecked: npm test passes" });
    const b = review("rb", { session: "w2" });
    const transcripts: Record<string, AgentMessage[]> = { w2: [run("1", "npm test"), result("1", false)] };
    const summary = reviewSummary([a, b], (s) => transcripts[s] ?? []);
    expect(summary.checks.map((c) => [c.command, c.text])).toEqual([["npm test", "Passed"]]);
    expect(summary.checked).toBe("Npm test passes");
  });
});

describe("a split task's one review of its parts", () => {
  async function split(items: ReviewItem[]) {
    const core = new FakeReviewCore();
    core.items = items;
    const inbox = new ReviewInbox(core);
    await inbox.show("p1");
    const reads = new ReviewReads();
    const task = new OpenReview(inbox, "lead", () => [], reads);
    let working = new Set<string>();
    task.parts = () =>
      ["s2", "s3"].map((session) => ({
        session,
        name: session === "s2" ? "docs" : "tests",
        working: working.has(session),
      }));
    const see = (session: string) => new OpenReview(inbox, session, () => [], reads).sawChanges();
    return { core, task, see, work: (s: string[]) => (working = new Set(s)) };
  }
  const part = (id: string, session: string, extra: Partial<ReviewItem> = {}) =>
    review(id, { session, mode: "isolated", files: [change(`${id}.md`)], ...extra });

  it("finds the next part not seen, and keeps all of them in order without them on screen", async () => {
    const { core, task, see } = await split([part("r2", "s2"), part("r3", "s3")]);
    expect(task.split).toBe(true);
    expect(task.list.repos.map((r) => r.name)).toEqual(["docs", "tests"]);
    expect(task.unseenPart).toBe("s2");
    see("s2");
    expect(task.unseenPart).toBe("s3");
    expect(task.shown).toBe(false);
    expect(await task.keep()).toBe(true);
    expect(core.sent("review.approve").map((c) => c.params.id)).toEqual(["r2", "r3"]);
    expect(task.said).toBe("Kept the work of all 2 agents.");
    expect(task.open).toEqual([]);
  });

  it("stops at a part that cannot be kept and sends the person to it; what was kept stays", async () => {
    const { core, task, see } = await split([
      part("r2", "s2"),
      part("r3", "s3", { behind: { files: 1, clashes: ["r3.md"], merges: true } }),
    ]);
    see("s2");
    see("s3");
    let calls = 0;
    const approve = core.call.bind(core);
    core.call = (async (request: Parameters<typeof approve>[0]) => {
      if (request.method === "review.approve" && ++calls === 2)
        core.failNext.set(
          "review.approve",
          new CoreError({ code: "conflict", message: "NOTES.md changed in the same place" }),
        );
      return approve(request);
    }) as typeof core.call;
    expect(await task.keep()).toBe(true);
    expect(task.said).toBe("Kept docs. tests needs its own decision.");
    expect(task.stuck).toBe("s3");
    expect(task.open.map((i) => i.id)).toEqual(["r3"]);
  });

  it("waits for a part still at work, and keeps nothing alone", async () => {
    const { task, see, work } = await split([part("r2", "s2"), part("r3", "s3")]);
    see("s2");
    see("s3");
    work(["s3"]);
    expect(task.keepAllWaits).toBe("Keep all waits for tests: still working.");
    expect(task.keeps).toEqual([]);
    expect(await task.keep()).toBe(false);
  });

  it("keeps a part with protected files on its own, with the looks of the part's own review", async () => {
    const { core, task, see } = await split([
      part("r2", "s2"),
      part("r3", "s3", { files: [change("r3.md"), change(".github/workflows/ci.yml", { protected: true })] }),
    ]);
    see("s2");
    see("s3");
    expect(task.keeps.map((i) => i.id)).toEqual(["r3"]);
    const own = openReview(task.inbox, "s3");
    const item = task.open[1] as ReviewItem;
    for (const f of item.files) own.looksAt(item).saw(item, f, item.fingerprint);
    expect(task.looksAt(item)).toBe(own.looksAt(item));
    expect(task.looksAt(item).tick(item, true)).toBe(true);
    expect(await task.keep()).toBe(true);
    expect(core.sent("review.approve").map((c) => c.params)).toEqual([
      { id: "r3", commit: null, include_protected: true },
    ]);
    expect(task.said).toBe("Kept tests. 1 agent waits.");
    own.close();
  });

  it("offers Undo only while every kept part can be undone, newest first", async () => {
    const { task } = await split([
      part("r2", "s2", { state: "approved", can_undo_keep: false }),
      part("r3", "s3", { state: "approved", can_undo_keep: true }),
    ]);
    expect(task.undoable).toEqual([]);
    const both = await split([
      part("r2", "s2", { state: "approved", can_undo_keep: true }),
      part("r3", "s3", { state: "approved", can_undo_keep: true }),
    ]);
    expect(both.task.undoable.map((i) => i.id)).toEqual(["r3", "r2"]);
  });
});
