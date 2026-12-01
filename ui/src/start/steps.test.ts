import { expect, it } from "vitest";
import { firstAgent, stepStates } from "./steps";

it("lets the folder be chosen before the agent is ready, and asks for the task only after a folder", () => {
  expect(stepStates(null, false)).toEqual(["now", "now", "later"]);
  expect(stepStates(false, true)).toEqual(["now", "done", "now"]);
  expect(stepStates(true, false)).toEqual(["done", "now", "later"]);
  expect(stepStates(true, true)).toEqual(["done", "done", "now"]);
});

it("gives the first task to Claude when it is ready, else to another ready agent", () => {
  expect(firstAgent(true, ["claude", "gemini"])).toBe("claude");
  expect(firstAgent(false, ["claude", "gemini"])).toBe("gemini");
  expect(firstAgent(false, ["claude"])).toBeNull();
});
