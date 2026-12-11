import { describe, expect, it, vi } from "vitest";
import type { ProjectId, SessionId } from "../lib/protocol";
import { runControl } from "./control";

describe("runControl", () => {
  it("runs only the press that was asked", async () => {
    const presses = { archive: vi.fn(async () => {}), unarchive: vi.fn(), closeProject: vi.fn(async () => {}) };
    await runControl({ archive: "s1" as SessionId }, presses);
    await runControl({ unarchive: "s2" as SessionId }, presses);
    await runControl({ close_project: "p1" as ProjectId }, presses);
    await runControl({ quit: true } as never, presses);
    expect(presses.archive.mock.calls).toEqual([["s1"]]);
    expect(presses.unarchive.mock.calls).toEqual([["s2"]]);
    expect(presses.closeProject.mock.calls).toEqual([["p1"]]);
  });
});
