import { describe, expect, it } from "vitest";
import { change, review } from "../inbox/fake-review";
import { decidedLine, failedCheck, gitWord, heldLine, keepLine, keepWaits, protectedTick } from "./decision";
import { isGenerated, onlyMoved, readLine, sizeLine, stepFrom, taskItems, taskReview } from "./model";
import { ReviewReads } from "./read.svelte";

const names: Record<string, string> = { p1: "spark-api", p2: "spark-web" };
const name = (item: { project: string }) => names[item.project] ?? item.project;

describe("a task's review", () => {
  it("takes the newest item of each repository of the session, in the task's order", () => {
    const items = [
      review("web-new", { project: "p2", task_repos: ["p1", "p2"] }),
      review("api", { project: "p1", task_repos: ["p1", "p2"] }),
      review("web-old", { project: "p2", task_repos: ["p1", "p2"] }),
      review("other", { session: "s2" }),
    ];
    expect(taskItems("s1", items).map((i) => i.id)).toEqual(["api", "web-new"]);
  });

  it("lists protected files first, then risky ones, the rest, others' files and generated files folded", () => {
    const item = review("r1", {
      files: [
        change("README.md"),
        change("src/app.ts"),
        change("dist/app.min.js"),
        change("package.json"),
        change(".claude/settings.json", { protected: true }),
        change("notes.txt", { by: "outside" }),
      ],
    });
    const { repos, files } = taskReview([item], name);
    expect(repos[0]?.name).toBeNull();
    expect(repos[0]?.groups.map((g) => [g.kind, g.label, g.folded, g.files.map((f) => f.file.path)])).toEqual([
      ["protected", "Can run code or change agent rules", false, [".claude/settings.json"]],
      ["risky", "Worth a careful look", false, ["package.json"]],
      ["changes", "Other changes", false, ["src/app.ts", "README.md"]],
      ["outside", "1 more file changed outside the agent's tools", true, ["notes.txt"]],
      ["generated", "Generated files", true, ["dist/app.min.js"]],
    ]);
    expect(files).toHaveLength(6);
    expect(files[0]).toMatchObject({ name: "settings.json", folder: ".claude" });
  });

  it("has no headings for one repository with one kind of change, and opens others' files when they are all", () => {
    const plain = taskReview([review("r1", { files: [change("a.ts"), change("b/c.ts")] })], name);
    expect(plain.repos[0]?.groups).toEqual([expect.objectContaining({ label: null, folded: false })]);
    const outside = taskReview([review("r2", { files: [change("x.md", { by: "outside" })] })], name);
    expect(outside.repos[0]?.groups[0]).toMatchObject({ kind: "outside", folded: false });
  });

  it("names repositories only for a task across several", () => {
    const items = taskItems("s1", [
      review("a", { project: "p1", task_repos: ["p1", "p2"] }),
      review("b", { project: "p2", task_repos: ["p1", "p2"], files: [change("x.ts"), change("y.ts")] }),
    ]);
    const { repos } = taskReview(items, name);
    expect(repos.map((r) => [r.name, r.count])).toEqual([
      ["spark-api", 1],
      ["spark-web", 2],
    ]);
  });

  it("walks every file with Next and Previous, generated ones too, and stops at the ends", () => {
    const list = taskReview([review("r1", { files: [change("a.ts"), change("b.ts"), change("c.snap")] })], name);
    const keys = list.files.map((f) => f.key);
    expect(stepFrom(list, null, 1)?.key).toBe(keys[0]);
    expect(stepFrom(list, keys[0] ?? null, 1)?.key).toBe(keys[1]);
    expect(stepFrom(list, keys[2] ?? null, 1)).toBeNull();
    expect(stepFrom(list, keys[0] ?? null, -1)).toBeNull();
    expect(stepFrom(list, "gone", 1)?.key).toBe(keys[0]);
  });

  it("knows generated files, but never a protected file or a lock file", () => {
    expect(isGenerated(change("src/__snapshots__/a.test.ts.snap"))).toBe(true);
    expect(isGenerated(change("api/v1.pb.go"))).toBe(true);
    expect(isGenerated(change("pnpm-lock.yaml"))).toBe(false);
    expect(isGenerated(change("build/hook.sh", { protected: true }))).toBe(false);
    // A table or a plot a script made is its result, not build output.
    expect([
      isGenerated(change("out/prices.csv")),
      isGenerated(change("out/plot.png")),
      isGenerated(change("out/app.js")),
    ]).toEqual([false, false, true]);
  });

  it("says how much is read and how big a change is", () => {
    const list = taskReview([review("r1", { files: [change("a.ts"), change("b.ts", { deletions: 0 })] })], name);
    expect(readLine(list, new Set([list.files[0]?.key ?? ""]))).toBe("1 of 2 read");
    expect(readLine(taskReview([review("r2", { files: [] })], name), new Set())).toBeNull();
    expect(sizeLine(change("a", { additions: 41, deletions: 6 }))).toBe("+41 −6");
    expect(sizeLine(change("a", { additions: 3, deletions: 0 }))).toBe("+3");
  });
});

describe("read marks and the place last seen", () => {
  it("keeps a mark until the agent changes the file again", () => {
    const reads = new ReviewReads();
    const first = taskReview([review("r1", { files: [change("a.ts")] })], name).files;
    const file = first[0];
    if (!file) throw new Error("no file");
    reads.mark("s1", file, true);
    expect(reads.readIn("s1", first)).toEqual(new Set([file.key]));
    expect(reads.readIn("s2", first).size).toBe(0);
    const again = taskReview([review("r1", { files: [change("a.ts", { additions: 9 })] })], name).files;
    expect(reads.readIn("s1", again).size).toBe(0);
    reads.mark("s1", file, false);
    expect(reads.readIn("s1", first).size).toBe(0);
  });

  it("counts a file that only moved as read, with no mark", () => {
    const reads = new ReviewReads();
    const moved = change("docs/b.md", { kind: "renamed", from: "a.md", additions: 0, deletions: 0 });
    const edited = change("docs/c.md", { kind: "renamed", from: "c.md", additions: 2, deletions: 1 });
    const list = taskReview([review("r1", { files: [moved, edited, change("x.ts")] })], name);
    expect([moved, edited, change("x.ts")].map(onlyMoved)).toEqual([true, false, false]);
    const disabled = change("a.test.ts.bak", { kind: "renamed", from: "a.test.ts", additions: 0, deletions: 0 });
    expect(onlyMoved(disabled)).toBe(false);
    const read = reads.readIn("s1", list.files);
    expect(readLine(list, read)).toBe("1 of 3 read");
    // Taking a mark off does not unread it.
    const file = list.files.find((f) => f.file === moved);
    if (!file) throw new Error("no file");
    reads.mark("s1", file, false);
    expect(reads.readIn("s1", list.files)).toEqual(read);
  });

  it("remembers the file and scroll per task; a new file starts at its top", () => {
    const reads = new ReviewReads();
    expect(reads.place("s1")).toEqual({ file: null, scroll: 0 });
    reads.show("s1", "p1\na.ts");
    reads.scrolled("s1", 320);
    reads.show("s1", "p1\na.ts");
    expect(reads.place("s1")).toEqual({ file: "p1\na.ts", scroll: 320 });
    reads.show("s1", "p1\nb.ts");
    expect(reads.place("s1")).toEqual({ file: "p1\nb.ts", scroll: 0 });
    expect(reads.place("s2")).toEqual({ file: null, scroll: 0 });
  });
});

describe("the decision bar's words", () => {
  it("says what Keep does and why it waits", () => {
    expect(keepLine([review("r1", { mode: "isolated" })], "main")).toBe(
      "Keep adds these changes to your project (branch main). Nothing is pushed.",
    );
    expect(keepLine([review("r1")], null)).toBe(
      "These changes are already in your folder; Keep accepts them. Nothing is pushed.",
    );
    // The agent's commit tool: Keep commits (and pushes), as the person asked.
    const commit = review("r1", { mode: "isolated", commit: "Add health", push: true });
    expect(keepLine([commit], "main")).toBe(
      "Keep commits these changes to your project (branch main) and pushes the branch, as you asked.",
    );
    expect([gitWord([commit]), gitWord([review("r1", { commit: "x" })]), gitWord([review("r1")])]).toEqual([
      "Keep, commit and push",
      "Keep and commit",
      "Keep changes",
    ]);
    const guarded = change(".mcp.json", { protected: true });
    expect(keepWaits(review("r1"), [guarded])).toBe("Look at 1 file first: it can run code or change agent rules.");
    expect(keepWaits(review("r1", { mode: "isolated" }), [guarded])).toBeNull();
    // The check before Keep still reads them (ADR 0033).
    expect(keepWaits(review("r1", { mode: "isolated", checking: true }), [])).toBe(
      "Checking these changes before Keep…",
    );
    expect(protectedTick([guarded], [guarded])).toEqual({
      label: "Also keep 1 file that can run code or change agent rules",
      waits: "Look at them first.",
    });
    expect(protectedTick([], [])).toBeNull();
  });

  it("names a failed check that counts and what a decided review is", () => {
    const stale = review("a", { check: { state: "failed", command: "t", stale: true } });
    const failed = review("b", { check: { state: "failed", command: "t" } });
    expect(failedCheck([stale])).toBeNull();
    expect(failedCheck([stale, failed])?.id).toBe("b");
    expect(decidedLine([review("a", { state: "approved" }), review("b", { state: "rejected" })])).toBe(
      "Kept, Discarded.",
    );
    expect(decidedLine([review("a", { state: "approved", auto_kept: true })])).toBe("Kept automatically.");
  });

  it("names why Ovra left the changes for the person", () => {
    expect(heldLine([review("a")])).toBeNull();
    expect(heldLine([review("a", { held: { kind: "clash", files: ["cart.js"] } })])).toBe(
      "Not kept automatically: cart.js changed in your project too.",
    );
    expect(heldLine([review("a", { held: { kind: "clash", files: ["a", "b", "c"] } })])).toBe(
      "Not kept automatically: 3 files changed in your project too.",
    );
    expect(heldLine([review("a", { held: { kind: "push" } })])).toBe(
      "Not kept automatically: Keep pushes it to a new pull request.",
    );
    expect(heldLine([review("a", { held: { kind: "tests" } })])).toBe(
      "Not kept automatically: it deletes, skips or weakens a test or a check.",
    );
    const skipped = { kind: "test_skipped", path: "site/app.test.js", line: 4, text: "fit('x')" } as const;
    expect(heldLine([review("a", { held: { kind: "tests", warning: skipped } })])).toBe(
      "Not kept automatically: site/app.test.js:4 skips a test.",
    );
    const config = { kind: "check_config", path: "tsconfig.json" } as const;
    expect(heldLine([review("a", { held: { kind: "tests", warning: config } })])).toBe(
      "Not kept automatically: tsconfig.json changes how the project is checked.",
    );
    expect(heldLine([review("a", { held: { kind: "checker" } })])).toBe(
      "Not kept automatically: the check before Keep did not pass.",
    );
  });
});
