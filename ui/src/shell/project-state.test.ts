import { describe, expect, it } from "vitest";
import type { AgentStatus, ReviewItem } from "../lib/protocol";
import { projectState } from "./project-state";

const s = (state: AgentStatus["state"]) => ({ status: { state } as AgentStatus });
const open = { state: "open" } as ReviewItem;
const waits = (item: ReviewItem) => item.state === "open";

describe("projectState", () => {
  it("says the most urgent thing: approvals, then review, then work", () => {
    expect(projectState([s("waiting_for_approval"), s("waiting_for_approval"), s("working")], [open], waits)).toEqual({
      kind: "needs-you",
      word: "Needs you · 2",
    });
    expect(projectState([s("waiting_for_approval")], [], waits)?.word).toBe("Needs you");
    expect(projectState([s("working")], [open], waits)).toEqual({ kind: "ready", word: "Ready for review" });
    expect(projectState([s("starting"), s("idle")], [], waits)).toEqual({ kind: "working", word: "Working" });
  });

  it("says nothing of a quiet project", () => {
    expect(projectState([s("idle"), s("stopped")], [{ state: "approved" } as ReviewItem], waits)).toBeNull();
  });
});
