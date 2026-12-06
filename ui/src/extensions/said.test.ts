import { expect, it } from "vitest";
import { parts, sentence } from "./said";

it("shows the parts between backticks as code", () => {
  expect(parts("It runs `tr a-z A-Z`.")).toEqual([
    { text: "It runs ", code: false },
    { text: "tr a-z A-Z", code: true },
    { text: ".", code: false },
  ]);
  expect(parts("No code here.")).toEqual([{ text: "No code here.", code: false }]);
  expect(parts("`a` and `b`")).toEqual([
    { text: "a", code: true },
    { text: " and ", code: false },
    { text: "b", code: true },
  ]);
  expect(parts("A lone ` stays.")).toEqual([{ text: "A lone ` stays.", code: false }]);
  expect(parts("`a` then ` lone")).toEqual([
    { text: "a", code: true },
    { text: " then ` lone", code: false },
  ]);
});

it("makes a refusal a sentence without changing names", () => {
  expect(sentence("the folder has no ovra-extension.json")).toBe("The folder has no ovra-extension.json.");
  expect(sentence("acme.zig was not added")).toBe("acme.zig was not added.");
  expect(sentence("view/x is a link")).toBe("view/x is a link.");
  expect(sentence("Its files changed.")).toBe("Its files changed.");
  expect(sentence("")).toBe("");
});
