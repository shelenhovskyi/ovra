import { expect, it } from "vitest";
import type { AgentMessage } from "../lib/protocol";
import { partRow, partsLabel, planSteps, taskParts } from "./rail";

const todo = (todos: unknown): AgentMessage => ({ kind: "tool_use", id: "t", name: "TodoWrite", input: { todos } });

it("reads the steps from the agent's last to-do list", () => {
  const messages: AgentMessage[] = [
    todo([{ content: "Old plan", status: "pending" }]),
    { kind: "assistant_text", text: "Planning." },
    todo([
      { content: "Read the export code", status: "completed" },
      { content: "Fix the button", status: "in_progress" },
      { content: "Add a test", status: "pending" },
      { content: " ", status: "pending" },
    ]),
  ];
  expect(planSteps(messages)).toEqual([
    { text: "Read the export code", state: "done" },
    { text: "Fix the button", state: "current" },
    { text: "Add a test", state: "todo" },
  ]);
  expect(planSteps([{ kind: "assistant_text", text: "No plan." }])).toEqual([]);
});

it("says each part's word and how many of them finished", () => {
  const parts = [
    partRow("a", "api", { state: "working" }, null, false),
    partRow("b", "ui", { state: "idle" }, "open", false),
    partRow("c", "docs", { state: "working" }, null, true),
  ];
  expect(parts.map((p) => p.line)).toEqual(["Working", "Ready for review", "Wants approval"]);
  expect(partsLabel(parts)).toBe("Parts · 1 of 3");
});

it("lists a task's parts from its workers, with the part that asks as wanting approval", () => {
  const worker = (name: string) => ({ kind: "worker" as const, name, coordinator: "c" });
  const sessions = {
    workers: () => ["a", "b", "gone"],
    roles: new Map<string, unknown>([
      ["a", worker("api")],
      ["b", worker("ui")],
    ]),
    byId: new Map([
      ["a", { status: { state: "working" } }],
      ["b", { status: { state: "idle" } }],
    ]),
    reviews: new Map([["b", { state: "open" }]]),
  };
  const rows = taskParts(sessions as never, { pending: [{ session: "a" }] } as never, "c");
  expect(rows.map((p) => `${p.name}: ${p.line}`)).toEqual(["api: Wants approval", "ui: Ready for review"]);
});
