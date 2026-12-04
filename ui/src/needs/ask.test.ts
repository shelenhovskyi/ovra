import { expect, it } from "vitest";
import { askLines } from "./ask";

it("puts a question's title on its line, or its first sentence when it has none", () => {
  expect(askLines({ text: "Sign in as test2. It signs the other out.", title: "Sign in" })).toEqual({
    title: "Sign in",
    more: "Sign in as test2. It signs the other out.",
  });
  expect(askLines({ text: "Sign in? It signs the other out." })).toEqual({
    title: "Sign in?",
    more: "It signs the other out.",
  });
  expect(askLines({ text: "Which simulator" })).toEqual({ title: "Which simulator", more: "" });
});
