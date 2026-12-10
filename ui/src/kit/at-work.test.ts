// The window's rule for "still at work" meets the core's (orchestration/state.rs) on one table.
import { expect, it } from "vitest";
import cases from "../../../docs/specs/flow-state.cases.json";
import type { AgentStatus } from "../lib/protocol";
import { atWork } from "./status";

it("meets the core's table of cases", () => {
  expect(cases.length).toBeGreaterThan(10);
  for (const c of cases) {
    const status = (c.status === "failed" ? { state: "failed", message: "x" } : { state: c.status }) as AgentStatus;
    const background = c.background ? [{ kind: "shell", description: "tests", started_ms: 1 }] : [];
    const info = { status, background, plan_wait_ms: c.plan_wait ? 1 : null } as Parameters<typeof atWork>[0];
    expect([c, atWork(info, c.setup_failed)]).toEqual([c, c.at_work]);
  }
});
