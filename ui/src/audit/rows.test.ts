import { describe, expect, it, onTestFinished, vi } from "vitest";
import type { AuditEntry, AuditEvent } from "../lib/protocol";
import { bash, entry } from "./fake-audit";
import { gather, rowOf, short, worthALook } from "./rows";

const call = (tool: string, input: unknown, by: "person" | "role" = "role"): AuditEvent => ({
  kind: "tool_decided",
  tool,
  input: { kind: "json", text: JSON.stringify(input) },
  allowed: true,
  by: by === "person" ? { kind: "person" } : { kind: "role" },
});

const said = (event: AuditEvent) => {
  const row = rowOf(entry(1, event));
  return [row.lead, row.code, row.quote, row.quiet];
};

describe("rowOf", () => {
  it("says Ovra's own tools in plain words and folds the routine ones", () => {
    expect(said(call("mcp__ovra__spawn_agent", { name: "cart-rename", task: "Rename" }))).toEqual([
      "Started agent cart-rename",
      null,
      null,
      false,
    ]);
    expect(said(call("mcp__ovra__spawn_agent", { name: "cart-rename", title: "Rename the cart" }))[0]).toBe(
      "Started agent Rename the cart",
    );
    expect(said(call("mcp__ovra__request_review", { summary: "Done: renamed" }))).toEqual([
      "Asked for review",
      null,
      "Done: renamed",
      false,
    ]);
    expect(said(call("mcp__ovra__read_output", { agent_id: "a1" }))).toEqual([
      "Read an agent's output",
      null,
      null,
      true,
    ]);
    // A message to another task is not routine: the person sees it in both tasks.
    expect(said(call("mcp__ovra__message_task", { task: "s7", text: "API changed" }))).toEqual([
      "Sent a message to another task",
      null,
      "API changed",
      false,
    ]);
    expect(said(call("mcp__ovra__claim", { paths: ["a.js"] }))[3]).toBe(true);
    expect(said(call("mcp__other__thing", { query: "x" }))).toEqual(["Used other: thing", "x", null, false]);
  });

  it("shows a command bare, a file with its verb, and never folds what a person decided or refused", () => {
    expect(said(bash(true))).toEqual(["", "ls", null, false]);
    expect(rowOf(entry(1, bash(true))).tone).toBe("person");
    expect(said(bash(false))).toEqual(["Refused", "ls", null, false]);
    expect(rowOf(entry(1, bash(false))).tone).toBe("refused");
    expect(said(call("Read", { file_path: "src/a.js" }))).toEqual(["Read", "src/a.js", null, true]);
    expect(said(call("Read", { file_path: "src/a.js" }, "person"))[3]).toBe(false);
    const edit: AuditEvent = {
      kind: "tool_decided",
      tool: "Edit",
      input: { kind: "file", path: "src/a.js", sha256: null },
      allowed: true,
      by: { kind: "role" },
    };
    expect(said(edit)).toEqual(["Edited", "src/a.js", null, false]);
  });

  it("says reviews, board answers and agent starts as people read them", () => {
    const kept: AuditEvent = { kind: "review_decided", review: "r1", action: "approved", files: ["a", "b"] };
    expect(said(kept)).toEqual(["You kept the changes · 2 files", null, null, false]);
    const settled: AuditEvent = { kind: "review_decided", review: "r2", action: "coordinator_kept", note: "keep it" };
    expect(said(settled)).toEqual(["The coordinator kept the changes, as you asked", null, "keep it", false]);
    const answer: AuditEvent = {
      kind: "board_entry",
      task: "t1",
      entry: "b1",
      author: { kind: "person" },
      what: "answer",
      text: "No",
    };
    expect(said(answer)).toEqual(["You answered", null, "No", false]);
    const started = { kind: "session_started", mode: "isolated", trusted: true } as const;
    expect(said({ ...started, sandbox: { name: "bwrap", network: "proxy" } } as AuditEvent)).toEqual([
      "Agent started",
      null,
      null,
      true,
    ]);
    expect(rowOf(entry(1, { ...started, sandbox: null })).tone).toBe("warn");
  });
});

describe("short", () => {
  it("keeps one short line of someone's words, cut at a word", () => {
    expect(short("Done: wrote SIGN_IN.md\nChecked: Not checked\nLeft: Nothing")).toBe("Done: wrote SIGN_IN.md");
    expect(short("The sign-in check calls Apple's server. Only the person answers what to do next.")).toBe(
      "The sign-in check calls Apple's server. Only the person…",
    );
    expect(short("  ")).toBeNull();
  });

  it("folds Ovra's bookkeeping calls away", () => {
    expect(said(call("mcp__ovra__set_steps", { steps: [] }))[3]).toBe(true);
    expect(said(call("mcp__ovra__request_settings_change", { changes: [] }))[3]).toBe(true);
  });
});

describe("gather", () => {
  const at = (seq: number, minute: number, event: AuditEvent, session: string | null): AuditEntry =>
    entry(seq, event, { session, at_ms: new Date(2026, 11, 3, 21, minute).getTime() });
  // Newest first, two agents of one task interleaved with a project entry.
  const entries = [
    at(6, 45, { kind: "review_decided", review: "r1", action: "approved" }, "w"),
    at(5, 45, call("mcp__ovra__read_output", {}), "c"),
    at(4, 43, call("mcp__ovra__send_message", {}), "c"),
    at(3, 43, call("Bash", { command: "perl -pi" }, "person"), "w"),
    at(2, 43, { kind: "trust_changed", trusted: true, fingerprint: null }, null),
    at(1, 43, call("mcp__ovra__spawn_agent", { name: "w" }), "c"),
  ];
  const how = (fold: boolean) => ({
    fold,
    groupOf: (e: AuditEntry) => (e.session ? "task:t1" : "project"),
    titleOf: (key: string) => (key === "project" ? "Project" : "Rename total"),
    agentOf: (e: AuditEntry) => (e.session === "w" ? "cart-rename" : e.session === "c" ? "Coordinator" : null),
  });

  it("names each task once, keeps what a person decided in view, says the time and the agent where it changes, and folds the rest", () => {
    // Times of today show without their date: the test runs on the entries' day.
    vi.useFakeTimers({ now: new Date(2026, 11, 3, 22, 0) });
    onTestFinished(() => {
      vi.useRealTimers();
    });
    const groups = gather(entries, how(true));
    expect(groups.map((g) => g.title)).toEqual(["Rename total", "Project"]);
    const rows = groups[0]?.items.map((i) => [i.row.lead || i.row.code, i.row.agent, i.row.time, i.fold?.length ?? 0]);
    expect(rows).toEqual([
      ["You kept the changes", "cart-rename", "21:45", 0],
      ["perl -pi", null, "21:43", 0],
      ["3 more steps", null, "", 3],
    ]);
    expect(groups[0]?.agents).toBe(true);
    expect(groups[1]?.agents).toBe(false);
  });

  it("says the day once, then only the time", () => {
    vi.useFakeTimers({ now: new Date(2026, 11, 6, 12, 0) });
    onTestFinished(() => {
      vi.useRealTimers();
    });
    const items = gather(entries, how(false))[0]?.items ?? [];
    const [day, ...times] = items.map((i) => i.row.time);
    // The day's words follow the machine's locale.
    expect(day).toMatch(/3.+21:45$/);
    expect(times).toEqual(["21:45", "21:43", "21:43", "21:43"]);
  });

  it("reads file writes one after another by one agent as one line", () => {
    const write = (seq: number, path: string, session = "w") =>
      at(seq, 40, call("Write", { file_path: path }), session);
    const items = gather([write(4, "c.md"), write(3, "b.md"), write(2, "a.md"), write(1, "a.md", "c")], how(false))[0]
      ?.items;
    expect(items?.map((i) => [i.row.lead, i.row.code, i.fold?.length ?? 0])).toEqual([
      ["Wrote 3 files", null, 3],
      ["Wrote", "a.md", 0],
    ]);
    const again = gather([write(2, "a.md"), write(1, "a.md")], how(false))[0]?.items;
    expect(again?.map((i) => [i.row.lead, i.row.code])).toEqual([["Wrote 2 times", "a.md"]]);
  });

  it("gathers refusals and starts without a sandbox from every task into Worth a look, the same step once, each entry kept", () => {
    const refused = (seq: number, host: string, session: string | null) =>
      at(seq, 30, { kind: "network_refused", host, reason: "not allowed" }, session);
    const unsandboxed = (seq: number, session: string) =>
      at(seq, 30, { kind: "session_started", mode: "direct", trusted: false, sandbox: null }, session);
    const groups = gather(
      [
        unsandboxed(5, "w"),
        refused(4, "http-intake.logs.us5.datadoghq.com:443", "w"),
        refused(3, "evil.example:443", "w"),
        unsandboxed(2, "c"),
        refused(1, "http-intake.logs.us5.datadoghq.com:443", null),
      ],
      how(true),
    );
    expect(worthALook(groups).map((l) => [l.row.lead, l.row.code, l.all.length, l.where])).toEqual([
      ["Agent started without a sandbox", null, 2, "Rename total"],
      ["Network refused", "http-intake.logs.us5.datadoghq.com:443", 2, "2 tasks"],
      ["Network refused", "evil.example:443", 1, "Rename total"],
    ]);
    // Every entry stays one press away under All: in a task, a fold, or Worth a look.
    const seen = [
      ...groups.flatMap((g) => g.items.flatMap((i) => (i.fold ?? [i.row]).map((r) => r.entry.seq))),
      ...worthALook(groups).flatMap((l) => l.all.map((a) => a.row.entry.seq)),
    ];
    expect(seen.sort()).toEqual([1, 2, 3, 4, 5]);
    expect(groups.map((g) => g.items.length)).toEqual([0, 0]);
  });

  it("keeps every entry under All, once", () => {
    const all = gather(entries, how(true));
    const seen = [
      ...all.flatMap((g) => g.items.flatMap((i) => (i.fold ?? [i.row]).map((r) => r.entry.seq))),
      ...worthALook(all).flatMap((l) => l.all.map((a) => a.row.entry.seq)),
    ];
    expect(seen.sort()).toEqual(entries.map((e) => e.seq).sort());
  });

  it("folds nothing under a filter", () => {
    const items = gather(entries, how(false))[0]?.items ?? [];
    expect(items.every((i) => i.fold === null)).toBe(true);
    expect(items).toHaveLength(5);
  });
});
