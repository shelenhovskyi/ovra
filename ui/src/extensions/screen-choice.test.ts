import { beforeEach, describe, expect, it, vi } from "vitest";
import { choose, chosen, fileType, opened, opening, TEXT } from "./screen-choice";

const table = { ext: "acme.csv-table", title: "Table" };
const chart = { ext: "acme.chart", title: "Chart" };

beforeEach(() => localStorage.clear());

describe("screen choice", () => {
  it("is kept per file type", () => {
    expect(fileType("data/a.CSV")).toBe(".csv");
    expect(fileType("Makefile")).toBe("makefile");
    expect(fileType(".env")).toBe(".env");
    expect(chosen("a.csv", [table, chart])).toEqual(table);
    choose("data/b.csv", chart.ext);
    expect(chosen("a.csv", [table, chart])).toEqual(chart);
    choose("a.csv", TEXT);
    expect(chosen("other/c.csv", [table, chart])).toBeNull();
    expect(chosen("a.tsv", [table])).toEqual(table);
    expect(chosen("a.csv", [])).toBeNull();
  });

  it("falls back to the first screen when the chosen one is gone", () => {
    choose("a.csv", "acme.gone");
    expect(chosen("a.csv", [table])).toEqual(table);
  });

  it("opens a type as Text after a restart while its screen was opening", async () => {
    opening("data/a.csv");
    opened();
    opening("data/b.csv");
    // Still opening in this run: nothing changes.
    expect(chosen("b.csv", [table])).toEqual(table);
    vi.resetModules();
    const restarted = await import("./screen-choice");
    expect(restarted.chosen("c.csv", [table])).toBeNull();
    expect(restarted.chosen("a.tsv", [table])).toEqual(table);
    expect(localStorage.getItem("ovra.screen-opening")).toBeNull();
  });
});
