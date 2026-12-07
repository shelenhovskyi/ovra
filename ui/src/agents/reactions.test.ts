import { expect, it } from "vitest";
import type { AgentMessage, Reaction } from "../lib/protocol";
import { emojiName, take } from "./reactions";

it("keeps one reaction per side and emoji, the last word winning, and drops what is taken back", () => {
  const list: AgentMessage[] = [];
  const numbers = new WeakMap<AgentMessage, number>();
  const reactions = new Map<number, Reaction[]>();
  const said: AgentMessage = { kind: "assistant_text", text: "Done." };
  take(said, 7, list, numbers, reactions);
  for (const [seq, back, emoji, by, off] of [
    [8, 1, "👍", "person", false],
    [9, 2, "👍", "person", false],
    [10, 3, "👍", "agent", false],
    [11, 4, "❤️", "person", false],
    [12, 5, "👍", "person", true],
  ] as const) {
    take({ kind: "reacted", back, emoji, by, ...(off ? { off } : {}) }, seq, list, numbers, reactions);
  }
  expect(list).toEqual([said]);
  expect(numbers.get(said)).toBe(7);
  expect(reactions.get(7)).toEqual([
    { emoji: "👍", by: "agent" },
    { emoji: "❤️", by: "person" },
  ]);
  take({ kind: "reacted", back: 6, emoji: "👍", by: "agent", off: true }, 13, list, numbers, reactions);
  take({ kind: "reacted", back: 7, emoji: "❤️", by: "person", off: true }, 14, list, numbers, reactions);
  expect(reactions.has(7)).toBe(false);
});

it("names quick emoji for screen readers and leaves others as they are", () => {
  expect(emojiName("👍")).toBe("Thumbs up");
  expect(emojiName("🦄")).toBe("🦄");
});
