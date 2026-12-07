import { expect, it } from "vitest";
import { askLines, whyAndRest } from "./ask";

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

it("keeps the first sentence of a card's text in sight and folds the rest", () => {
  expect(whyAndRest("The task needs the backend's code to check the API. It is not open yet.")).toEqual({
    why: "The task needs the backend's code to check the API.",
    rest: "It is not open yet.",
  });
  expect(whyAndRest("")).toEqual({ why: "", rest: "" });
});
