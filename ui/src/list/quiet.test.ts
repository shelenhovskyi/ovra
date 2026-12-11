// A project's block shrinks to one line only when nothing in it is new, at work or waits.
import { describe, expect, it } from "vitest";
import cases from "../../../docs/specs/flow-state.cases.json";
import type { AgentStatus } from "../lib/protocol";
import { type BlockFacts, quiet } from "./quiet";

const idle: BlockFacts = {
  head: true,
  rows: 0,
  foldOpen: false,
  waits: 0,
  unread: 0,
  sessions: [{ status: { state: "stopped" }, background: [], plan_wait_ms: null }],
  answering: false,
  draft: false,
  keptUncommitted: false,
};

describe("quiet", () => {
  it("is a line when nothing goes on", () => {
    expect(quiet(idle)).toBe(true);
  });

  it("is a card for each thing that goes on or waits", () => {
    const loud: Partial<BlockFacts>[] = [
      { head: false },
      { rows: 1 },
      { foldOpen: true },
      { waits: 1 },
      { unread: 1 },
      { answering: true },
      { draft: true },
      { keptUncommitted: true },
    ];
    for (const change of loud) expect([change, quiet({ ...idle, ...change })]).toEqual([change, false]);
  });

  it("is a card while any session is at work, by the core's table of cases", () => {
    for (const c of cases) {
      const status = (c.status === "failed" ? { state: "failed", message: "x" } : { state: c.status }) as AgentStatus;
      const background = c.background ? [{ kind: "shell", description: "tests", started_ms: 1 }] : [];
      const session = { status, background, plan_wait_ms: c.plan_wait ? 1 : null, setupFailed: c.setup_failed };
      const facts = { ...idle, sessions: [session] } as unknown as BlockFacts;
      expect([c, quiet(facts)]).toEqual([c, !c.at_work]);
    }
  });
});
