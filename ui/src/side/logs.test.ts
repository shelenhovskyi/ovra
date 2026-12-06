import { describe, expect, it } from "vitest";
import type { LogEntry } from "../lib/protocol";
import { addPage, askText, shownLines, sourceName, timeOf } from "./logs";

const entry = (n: number, level: LogEntry["level"] = "info", source = "server:srv1"): LogEntry => ({
  n,
  source,
  at_ms: 0,
  level,
  text: `line ${n}`,
});

describe("logs tab", () => {
  it("adds only new lines and keeps the newest up to the cap", () => {
    const kept = [entry(1), entry(2)];
    const next = addPage(kept, { sources: [], entries: [entry(2), entry(3), entry(4)], next: 4 }, 3);
    expect(next.map((e) => e.n)).toEqual([2, 3, 4]);
  });

  it("shows one source or all, errors only or all", () => {
    const lines = [entry(1), entry(2, "error"), entry(3, "error", "run:ovra-run-1")];
    expect(shownLines(lines, null, true).map((e) => e.n)).toEqual([2, 3]);
    expect(shownLines(lines, "server:srv1", false).map((e) => e.n)).toEqual([1, 2]);
  });

  it("names sources, times and what goes to the agent", () => {
    const sources = [{ id: "server:srv1", kind: "server" as const, label: "web" }];
    expect(sourceName(sources, "server:srv1")).toBe("web");
    expect(sourceName(sources, "run:x")).toBe("run:x");
    expect(timeOf(new Date(2026, 0, 1, 9, 5, 7).getTime())).toBe("09:05:07");
    const long = { ...entry(7, "error"), text: "x".repeat(400) };
    const ask = askText(long, "web");
    expect(ask.startsWith("Fix this error from web (log line 7, logs_read):\n")).toBe(true);
    expect(ask.endsWith("…")).toBe(true);
  });
});
