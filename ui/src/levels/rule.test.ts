import { expect, it } from "vitest";
import type { SessionInfo } from "../lib/protocol";
import { hasLong, MODELS, ruleFrom, startLevels } from "./rule";
import { contextLine, levelWord, taskWord, whyLine } from "./words";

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
  expect(taskWord(lead, [part])).toEqual({ word: "Models per agent", auto: true });
  const fixed = { ...lead, model: "opus", pick: { by: "person" } } as unknown as SessionInfo;
  expect(taskWord(fixed, [part])).toEqual({ word: "Opus", auto: false });
});

it("says how full a task's context is", () => {
  const usage = { input_tokens: 0, output_tokens: 0, cost_micro_usd: null };
  expect(contextLine(usage)).toBeNull();
  expect(contextLine({ ...usage, context_tokens: 900 })).toBe("Context: 900 tokens");
  expect(contextLine({ ...usage, context_tokens: 150_000, context_window: 200_000 })).toBe(
    "Context: 150k of 200k tokens (75%)",
  );
  expect(contextLine({ ...usage, context_tokens: 1_250_000, context_window: 2_000_000 })).toBe(
    "Context: 1.3M of 2M tokens (63%)",
  );
});

it("every model but Haiku has a long context", () => {
  expect(MODELS.filter(hasLong)).toEqual(["fable", "opus", "sonnet"]);
  expect(hasLong(undefined)).toBe(false);
});
