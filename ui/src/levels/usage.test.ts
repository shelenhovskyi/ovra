import { expect, it } from "vitest";
import { contextPercent, planWord, resetWord } from "./usage";

const usage = { input_tokens: 0, output_tokens: 0, cost_micro_usd: null };

it("the context share needs both numbers from the agent", () => {
  expect(contextPercent(undefined)).toBeNull();
  expect(contextPercent({ ...usage, context_tokens: 10 })).toBeNull();
  expect(contextPercent({ ...usage, context_tokens: 140_000, context_window: 200_000 })).toBe(70);
  expect(contextPercent({ ...usage, context_tokens: 300_000, context_window: 200_000 })).toBe(100);
});

it("a reset says its day only beyond a day, and the plan word waits for 80%", () => {
  const now = new Date(2026, 11, 3, 17, 0).getTime();
  expect(resetWord(new Date(2026, 11, 4, 9, 5).getTime(), now)).toBe("09:05");
  expect(resetWord(new Date(2026, 11, 7, 9, 0).getTime(), now)).toBe("Mon 09:00");
  expect(planWord([], now)).toBeNull();
  expect(planWord([{ name: "5 hours", used_percent: 79 }], now)).toBeNull();
  expect(
    planWord(
      [
        { name: "5 hours", used_percent: 81 },
        { name: "Week", used_percent: 95, resets_at_ms: new Date(2026, 11, 7, 9, 0).getTime() },
      ],
      now,
    ),
  ).toBe("Limit 95% · resets Mon 09:00");
});
