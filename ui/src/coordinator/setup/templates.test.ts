import { expect, it } from "vitest";
import type { Listed } from "../../lib/protocol";
import { custom } from "./team.svelte";
import { bodyOf, fromSubagent, nameFrom, problemOf, summary, usable } from "./templates";

it("says who a template is and what it does in one line", () => {
  expect(summary({ name: "planner", agent: "claude", model: "opus", does: "plans" })).toBe("Claude Opus · Plans");
  expect(summary({ name: "builder", agent: "codex", does: "builds" })).toBe("Codex · Builds");
  expect(summary({ name: "x" })).toBe("Claude");
});

it("checks a template's name and lengths before the core does", () => {
  expect(problemOf({ name: "builder" }, [])).toBeNull();
  expect(problemOf({ name: "Builder" }, [])).toContain("a–z");
  expect(problemOf({ name: "" }, [])).toContain("Name");
  expect(problemOf({ name: "builder" }, ["builder"])).toContain("already");
  expect(problemOf({ name: "b", when: "w".repeat(201) }, [])).toContain("200");
});

it("offers a step only the templates in use that do its work, once each", () => {
  const listed: Listed[] = [
    { place: "project", template: { name: "builder", agent: "codex", does: "builds" } },
    {
      place: "personal",
      template: { name: "builder", does: "builds" },
      problem: "This project's template of the same name is used.",
    },
    { place: "personal", template: { name: "checker", agent: "gemini", does: "checks" } },
    { place: "project", template: { name: "broken" }, problem: "Used once you trust this project." },
    { place: "personal", template: { name: "reader", does: "researches" } },
  ];
  expect(usable(listed, ["builds", "researches"]).map((t) => t.name)).toEqual(["builder", "reader"]);
  expect(usable(listed, ["checks"]).map((t) => t.name)).toEqual(["checker"]);
});

it("makes a Claude template that builds from a Claude subagent", () => {
  expect(nameFrom("Code Reviewer!")).toBe("code-reviewer");
  expect(bodyOf("---\nname: x\n---\n\nReview the diff.\n")).toBe("Review the diff.");
  expect(fromSubagent("Code Reviewer", "Use after  changes.", "---\nname: x\n---\nReview the diff.")).toEqual({
    name: "code-reviewer",
    agent: "claude",
    does: "builds",
    when: "Use after changes.",
    instructions: "Review the diff.",
  });
  expect(fromSubagent("!!!", null, "")).toBeNull();
});

it("says Custom only for a number of the person's own that is not the level's", () => {
  expect(custom({ computer: "balanced" })).toBeNull();
  expect(custom({ computer: "balanced", agents_at_once: 3 })).toBeNull();
  expect(custom({ computer: "balanced", agents_at_once: 5 })).toBe(5);
  expect(custom({ computer: "most", agents_at_once: 3 })).toBe(3);
});
