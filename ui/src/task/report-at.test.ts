import { expect, it } from "vitest";
import type { AgentMessage } from "../lib/protocol";
import { reportAt } from "./report-at";

it("opens at the lead's last words written by the report, not a subagent's or later ones", () => {
  const messages: AgentMessage[] = [
    { kind: "user_text", from: "person", text: "Look it up" },
    { kind: "assistant_text", text: "Looking.", at_ms: 10 },
    { kind: "assistant_text", text: "Found three.", at_ms: 20 },
    { kind: "assistant_text", text: "A subagent's", parent: "x", at_ms: 21 },
    { kind: "user_text", from: "person", text: "More?" },
    { kind: "assistant_text", text: "Later words", at_ms: 90 },
  ];
  expect(reportAt(messages, 30)).toBe(2);
  expect(reportAt(messages, 100)).toBe(5);
  expect(reportAt(messages, 5)).toBeNull();
  expect(reportAt([{ kind: "assistant_text", text: "No time" }], 5)).toBe(0);
});
