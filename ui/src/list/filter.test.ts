import { expect, it } from "vitest";
import type { Card } from "../home/cards";
import { marked, matches } from "./filter";

const card = (title: string, patch: Partial<Card> = {}): Card =>
  ({
    id: title,
    title,
    word: "working",
    needs: null,
    line: "",
    since: null,
    parts: [],
    repos: [],
    column: "working",
    follows: null,
    after: null,
    ...patch,
  }) as Card;

it("keeps tasks whose name or an agent's name holds the words, case and spaces aside", () => {
  const redo = card("Fix Redo in the studio");
  const docs = card("Update the docs", { parts: [{ id: "a", name: "Redo: action stack", word: "working" }] });
  const other = card("Onboarding icons");
  expect([redo, docs, other].filter((c) => matches(c, "  redo ", null)).map((c) => c.id)).toEqual([
    "Fix Redo in the studio",
    "Update the docs",
  ]);
  expect(matches(other, "", null)).toBe(true);
});

it("narrows by one state chip, an agent's state counting for its task", () => {
  const asks = card("Settings", { word: "wants-approval", needs: "approval" });
  const partAsks = card("Board", { parts: [{ id: "a", name: "API", word: "asks-you" }] });
  const ready = card("Onboarding", { word: "ready-for-review", needs: "review" });
  const done = card("Old", { word: "kept" });
  const all = [asks, partAsks, ready, done];
  expect(all.filter((c) => matches(c, "", "needs")).map((c) => c.id)).toEqual(["Settings", "Board"]);
  expect(all.filter((c) => matches(c, "", "ready")).map((c) => c.id)).toEqual(["Onboarding"]);
  expect(all.filter((c) => matches(c, "", "working")).map((c) => c.id)).toEqual(["Board"]);
});

it("cuts the matched words out for marking, and nothing without a match", () => {
  expect(marked("Fix Redo in the studio", "redo")).toEqual({ before: "Fix ", hit: "Redo", after: " in the studio" });
  expect(marked("Fix it", "redo")).toBeNull();
  expect(marked("Fix it", " ")).toBeNull();
});
