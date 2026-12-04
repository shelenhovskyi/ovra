import { expect, it } from "vitest";
import { briefOf } from "./brief";

const long = `Triage TestFlight feedback. Read-only task: do NOT edit any tracked file.\n\n${"Context line. ".repeat(40)}`;

it("folds a long message to its first sentence and the rest", () => {
  expect(briefOf(long)).toEqual({
    title: "Triage TestFlight feedback.",
    rest: expect.stringMatching(/^Read-only task: do NOT edit/),
  });
});

it("shows a short message whole", () => {
  expect(briefOf("Fix the login test.\nThen run it.")).toBeNull();
});

it("folds a message of many short lines", () => {
  expect(briefOf("one\ntwo\nthree\nfour\nfive\nsix\nseven")?.title).toBe("one");
});

it("cuts a first sentence too long for a heading at a word", () => {
  const brief = briefOf(`${"word ".repeat(100)}end.`);
  expect(brief?.title.endsWith("word…")).toBe(true);
  expect(brief?.title.length).toBeLessThanOrEqual(121);
  expect(brief?.rest.startsWith("word")).toBe(true);
});

it("folds what the Coordinator sends a part sooner, without saying again who sent it", () => {
  const text = `Coordinator: the person asks to put the build on the phone again. First check the phone is still connected, then rebuild incrementally with the same command, reinstall it and launch the app again.`;
  expect(briefOf(text)).toBeNull();
  expect(briefOf(text, true)).toEqual({
    title: "The person asks to put the build on the phone again.",
    rest: expect.stringMatching(/^First check/),
  });
});
