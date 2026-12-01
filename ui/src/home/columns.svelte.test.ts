import { describe, expect, it } from "vitest";
import type { Needs, Word } from "../kit/status";
import type { Card, Column } from "./cards";
import { Columns, FINISHED_SHOWN } from "./columns.svelte";

const WORDS: Record<Column, Word> = { needs: "wants-approval", working: "working", finished: "kept" };

function card(id: string, column: Column, needs: Needs | null = column === "needs" ? "approval" : null): Card {
  return {
    id,
    title: id,
    word: WORDS[column],
    needs,
    line: "",
    since: null,
    parts: [],
    repos: [],
    column,
    full: false,
  };
}

const ids = (board: Columns, column: Column) => board.drawn(column).map((c) => c.id);
const all = (board: Columns) => ({
  needs: ids(board, "needs"),
  working: ids(board, "working"),
  finished: ids(board, "finished"),
});

describe("the board's columns", () => {
  it("adds a new task at the end of Working and changes no other order", () => {
    const board = new Columns();
    board.update([card("a", "working"), card("b", "needs"), card("c", "working")]);
    board.hold("pointer", true);
    board.update([card("a", "working"), card("b", "needs"), card("c", "working"), card("d", "working")]);
    expect(all(board)).toEqual({ needs: ["b"], working: ["a", "c", "d"], finished: [] });
  });

  it("settles an answered card in place and lowers the count at once", () => {
    const board = new Columns();
    board.update([card("a", "needs"), card("b", "needs")]);
    board.hold("sheet", true);
    board.update([card("a", "working"), card("b", "needs")]);
    expect(ids(board, "needs")).toEqual(["a", "b"]);
    expect(board.settled("a")).toBe("working");
    expect(board.drawn("needs")[0]?.word).toBe("working");
    expect([board.count("needs"), board.count("working")]).toEqual([1, 1]);
  });

  it("moves settled cards when the last thing that held them lets go", () => {
    for (const hold of ["pointer", "focus", "sheet", "list"] as const) {
      const board = new Columns();
      board.update([card("a", "needs"), card("b", "working")]);
      board.hold(hold, true);
      board.update([card("a", "finished"), card("b", "working")]);
      expect(board.settled("a")).toBe("finished");
      board.hold(hold, false);
      expect(all(board)).toEqual({ needs: [], working: ["b"], finished: ["a"] });
    }
  });

  it("never moves a card while the pointer is over the board, whatever else lets go", () => {
    const board = new Columns();
    board.update([card("a", "needs")]);
    board.hold("pointer", true);
    board.hold("sheet", true);
    board.update([card("a", "working")]);
    board.hold("sheet", false);
    board.hold("focus", false);
    expect(board.tidy()).toEqual([]);
    expect(board.settled("a")).toBe("working");
    board.hold("pointer", false);
    expect(board.settled("a")).toBeNull();
  });

  it("moves cards at once while nothing is in use", () => {
    const board = new Columns();
    board.update([card("a", "working")]);
    board.update([card("a", "needs")]);
    expect(all(board)).toEqual({ needs: ["a"], working: [], finished: [] });
  });

  it("returns a settled card to waiting in place when it needs the person again", () => {
    const board = new Columns();
    board.update([card("a", "needs"), card("b", "needs")]);
    board.hold("list", true);
    board.update([card("a", "working"), card("b", "needs")]);
    board.update([card("a", "needs", "question"), card("b", "needs")]);
    expect(board.settled("a")).toBeNull();
    expect(ids(board, "needs")).toEqual(["a", "b"]);
    expect(board.count("needs")).toBe(2);
  });

  it("tidies Needs you into the list's order: approvals, questions, failures, reviews", () => {
    const board = new Columns();
    board.hold("focus", true);
    board.update([card("r", "needs", "review"), card("f", "needs", "failed"), card("q", "needs", "question")]);
    board.update([
      card("r", "needs", "review"),
      card("f", "needs", "failed"),
      card("q", "needs", "question"),
      card("a", "needs", "approval"),
    ]);
    expect(ids(board, "needs")).toEqual(["r", "f", "q", "a"]);
    board.hold("focus", false);
    expect(ids(board, "needs")).toEqual(["a", "q", "f", "r"]);
  });

  it("tidies when focus leaves a column even with a sheet open, and says which cards moved", () => {
    const board = new Columns();
    board.update([card("a", "needs"), card("b", "needs")]);
    board.hold("sheet", true);
    board.update([card("a", "working"), card("b", "needs")]);
    expect(board.tidy().map((c) => c.id)).toEqual(["a"]);
    expect(board.tidy()).toEqual([]);
    board.hold("focus", true);
    board.update([card("a", "working"), card("b", "finished")]);
    board.hold("focus", false);
    expect(all(board)).toEqual({ needs: [], working: ["a"], finished: ["b"] });
  });

  it("shows the newest finished cards first, a few of them, and drops removed cards", () => {
    const board = new Columns();
    const finished = Array.from({ length: FINISHED_SHOWN + 2 }, (_, i) => card(`f${i}`, "finished"));
    board.update(finished);
    expect(ids(board, "finished")).toEqual(["f5", "f4", "f3", "f2"]);
    expect(board.count("finished")).toBe(FINISHED_SHOWN + 2);
    board.update(finished.slice(0, 2));
    expect(ids(board, "finished")).toEqual(["f1", "f0"]);
    expect(board.size).toBe(2);
  });
});
