import { describe, expect, it } from "vitest";
import { change, review } from "./fake-review";
import { MAX_PROBLEMS, opinionPrompt, problemComment, readOpinion, reviewers } from "./second-opinion";

describe("reviewers", () => {
  it("asks another vendor first, then a fresh Claude session", () => {
    expect(reviewers("claude", ["claude", "gemini", "codex"], true)).toEqual(["gemini", "codex", "claude"]);
    expect(reviewers("gemini", ["claude", "gemini", "codex"], true)).toEqual(["codex", "claude"]);
    // An agent that is not ready is not offered.
    expect(reviewers("claude", ["claude", "codex"], true)).toEqual(["codex", "claude"]);
    expect(reviewers("claude", ["claude"], true)).toEqual(["claude"]);
  });

  it("lets only Claude read the main checkout", () => {
    expect(reviewers("claude", ["claude", "gemini", "codex"], false)).toEqual(["claude"]);
    expect(reviewers(null, ["gemini"], false)).toEqual([]);
  });
});

describe("opinionPrompt", () => {
  it("asks for problems in one shape and sends no secret's contents", () => {
    const item = review("r1", { summary: "Fixed it.", files: [change("src/a.ts"), change(".env")] });
    const prompt = opinionPrompt(item, "Fix the loop", [
      { path: "src/a.ts", patch: "@@ -1 +1 @@\n-a\n+b" },
      { path: ".env", patch: "+PASSWORD=hunter2" },
    ]);
    expect(prompt.split("\n")[0]).toBe("Review these changes in 2 files");
    expect(prompt).toContain("- [high] path/to/file.ts:42 - what is wrong and why it matters");
    expect(prompt).toContain("No problems found.");
    expect(prompt).toContain("Task: Fix the loop");
    expect(prompt).toContain("--- src/a.ts\n@@ -1 +1 @@\n-a\n+b");
    expect(prompt).not.toContain("hunter2");
  });
});

describe("readOpinion", () => {
  const paths = ["src/a.ts", "README.md"];

  it("reads problems in changed files only, in order", () => {
    const answer = [
      "Here is what I found:",
      "- [HIGH] `src/a.ts`:12 - The loop skips the last item.",
      "2. [low] README.md — A typo.",
      "- [medium] other.ts:3 - Not a changed file.",
      "- [urgent] src/a.ts:1 - Not a severity.",
      "Some closing words.",
    ].join("\n");
    expect(readOpinion(answer, paths)).toEqual({
      problems: [
        { severity: "high", path: "src/a.ts", line: 12, text: "The loop skips the last item." },
        { severity: "low", path: "README.md", line: null, text: "A typo." },
      ],
    });
  });

  it("says when there is nothing, and gives up on an answer of another shape", () => {
    expect(readOpinion("No problems found.", paths)).toEqual({ problems: [] });
    expect(readOpinion("I looked.\nno problems found", paths)).toEqual({ problems: [] });
    expect(readOpinion("It looks fine to me overall.", paths)).toBeNull();
    expect(readOpinion("", paths)).toBeNull();
  });

  it("drops hidden characters, cuts long lines and keeps at most a dozen", () => {
    const sneaky = readOpinion("- [high] src/a.ts:1 - Safe‮.exe\u0007 here", paths);
    expect(sneaky?.problems[0]?.text).toBe("Safe.exe here");
    const long = readOpinion(`- [low] src/a.ts:2 - ${"x".repeat(500)}`, paths);
    expect(long?.problems[0]?.text).toHaveLength(300);
    const many = Array.from({ length: 20 }, (_, i) => `- [low] README.md:${i + 1} - Problem ${i}.`).join("\n");
    expect(readOpinion(many, paths)?.problems).toHaveLength(MAX_PROBLEMS);
  });
});

describe("problemComment", () => {
  it("names the place for the agent", () => {
    expect(problemComment({ severity: "high", path: "src/a.ts", line: 12, text: "Off by one." })).toBe(
      "A second opinion found this in src/a.ts:12: Off by one.",
    );
    expect(problemComment({ severity: "low", path: "README.md", line: null, text: "Typo." })).toBe(
      "A second opinion found this in README.md: Typo.",
    );
  });
});
