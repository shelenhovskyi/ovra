import { expect, it } from "vitest";
import type { SessionInfo } from "../lib/protocol";
import type { SessionRole } from "./sessions.svelte";
import { pillName, taskQuery, taskRows } from "./task-context";

it("opens at a word's start only, and leaves `@#` to GitHub", () => {
  expect(taskQuery("like #", 6)).toEqual({ start: 5, query: "" });
  expect(taskQuery("#log", 4)).toEqual({ start: 0, query: "log" });
  expect(taskQuery("as in ＃log", 10)).toEqual({ start: 6, query: "log" });
  expect(taskQuery("issue@#12", 9)).toBeNull();
  expect(taskQuery("@#12", 4)).toBeNull();
  expect(taskQuery("C#", 2)).toBeNull();
  expect(taskQuery("#log in", 7)).toBeNull();
});

const info = (id: string, title: string, started: number, state = "idle") =>
  ({ id, project: "p1", title, started_ms: started, status: { state } }) as unknown as SessionInfo;

it("lists the project's tasks newest first, without parts or the box's own task", () => {
  const sessions = [
    info("s1", "Fix the login", 1),
    info("s2", "login part", 2),
    info("s3", "Add a test", 3, "working"),
    info("s4", "Ship it", 4),
  ];
  const roles = new Map<string, SessionRole>([
    ["s1", { kind: "coordinator", task: "t1" }],
    ["s2", { kind: "worker", coordinator: "s1" } as unknown as SessionRole],
  ]);
  const rows = taskRows(sessions, roles, new Set(["s1"]), "s4", "", 8);
  expect(rows).toEqual([
    { task: "s3", label: "Add a test", detail: "Working" },
    { task: "s1", label: "Fix the login", detail: "Archived" },
  ]);
  expect(taskRows(sessions, roles, new Set(), "new:p1", "login", 8).map((r) => r.task)).toEqual(["s1"]);
});

it("names a long task short in the sentence", () => {
  expect(pillName("Fix the login")).toBe("Fix the login");
  expect(pillName("Make the settings window remember its size and place")).toBe("Make the settings window rememb…");
});
