import { expect, it } from "vitest";
import { actsByReply, openLabel } from "./needs-acts";

it("gives each reply the presses said for the same message after it, and none to others", () => {
  const act = { item: 1, sessions: ["s1"] };
  const acts = actsByReply([
    { id: 1, at_ms: 0, kind: "you", text: "status?" },
    { id: 2, at_ms: 0, kind: "reply", reply_to: 1, text: "## Needs you\n- Look at it." },
    { id: 3, at_ms: 0, kind: "needs_acts", reply_to: 1, acts: [act] },
    { id: 4, at_ms: 0, kind: "you", text: "thanks" },
    { id: 5, at_ms: 0, kind: "reply", reply_to: 4, text: "Sure." },
  ] as never);
  expect([...acts]).toEqual([[2, [act]]]);
});

it("words the press by what the task waits for now", () => {
  expect(openLabel("ready-for-review")).toBe("Look");
  expect(openLabel("asks-you")).toBe("Answer");
  expect(openLabel("wants-approval")).toBe("Answer");
  expect(openLabel("kept")).toBe("Open");
  expect(openLabel(null)).toBe("Open");
});
