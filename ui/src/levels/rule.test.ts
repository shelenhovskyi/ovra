import { expect, it } from "vitest";
import type { SessionInfo } from "../lib/protocol";
import { ruleFrom, startLevels } from "./rule";
import { levelWord, taskWord, whyLine } from "./words";

it("a stored rule reads back, and a broken one is Auto", () => {
  expect(ruleFrom({ kind: "cap", model: "sonnet", effort: "high" })).toEqual({
    kind: "cap",
    model: "sonnet",
    effort: "high",
  });
  expect(ruleFrom({ kind: "cap", model: "gpt" })).toEqual({ kind: "auto" });
  expect(ruleFrom({ kind: "always", effort: "low" })).toEqual({ kind: "always", model: null, effort: "low" });
  expect(ruleFrom("cap")).toEqual({ kind: "auto" });
});

it("a rule becomes the levels a new task starts with", () => {
  expect(startLevels({ kind: "auto" })).toBeNull();
  expect(startLevels({ kind: "cap", model: "sonnet", effort: "high" })).toEqual({
    cap: { model: "sonnet", effort: "high" },
  });
  expect(startLevels({ kind: "always", model: "haiku", effort: null })).toEqual({
    fixed: { model: "haiku" },
    from_settings: true,
  });
  expect(startLevels({ kind: "always", model: null, effort: null })).toBeNull();
});

it("the header says the level in a few words and the menu says who chose it", () => {
  expect(levelWord({ model: "sonnet", effort: "medium" })).toBe("Sonnet · medium");
  expect(levelWord({ model: "opus", context: "long" })).toBe("Opus · long");
  expect(levelWord({ effort: "xhigh" })).toBe("Default model · extra high");
  expect(whyLine({ by: "coordinator", why: "A small change in 2 files." })).toBe(
    "Picked by the Coordinator: A small change in 2 files.",
  );
  expect(whyLine(undefined)).toBe("Your account's own model and effort.");
  const lead = { id: "s1", model: undefined } as unknown as SessionInfo;
  const part = { id: "s2", model: "haiku", pick: { by: "coordinator" } } as unknown as SessionInfo;
  expect(taskWord(lead, [part])).toEqual({ word: "Auto", auto: true });
  const fixed = { ...lead, model: "opus", pick: { by: "person" } } as unknown as SessionInfo;
  expect(taskWord(fixed, [part])).toEqual({ word: "Opus", auto: false });
});
