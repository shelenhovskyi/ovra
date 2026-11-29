import { flushSync, mount, unmount } from "svelte";
import { expect, it } from "vitest";
import type { AgentStatus } from "../lib/protocol";
import StatusGlyph from "./StatusGlyph.svelte";
import { isStill, STATUS_WORD, statusKind } from "./status";

const at = (state: AgentStatus["state"]): AgentStatus =>
  (state === "failed" ? { state, message: "boom" } : { state }) as AgentStatus;

it("puts every agent state into one of the five kinds the person sees", () => {
  const states: AgentStatus["state"][] = [
    "queued",
    "preparing",
    "starting",
    "working",
    "waiting_for_approval",
    "idle",
    "stopped",
    "failed",
  ];
  const kinds = Object.fromEntries(states.map((s) => [s, [statusKind(at(s)), statusKind(at(s), true)]]));
  expect(kinds).toEqual({
    queued: ["working", "working"],
    preparing: ["working", "working"],
    starting: ["working", "working"],
    working: ["working", "working"],
    waiting_for_approval: ["needs-you", "needs-you"],
    idle: ["done", "ready"],
    stopped: ["done", "ready"],
    failed: ["failed", "failed"],
  });
  expect(isStill(at("queued"))).toBe(true);
  expect(isStill(at("working"))).toBe(false);
  expect(Object.values(STATUS_WORD)).toEqual(["Working", "Needs you", "Ready", "Done", "Failed"]);
});

it("draws a decorative glyph that names its kind", () => {
  const target = document.createElement("div");
  const glyph = mount(StatusGlyph, { target, props: { kind: "working", still: true } });
  flushSync();
  const span = target.querySelector("span");
  expect(span?.getAttribute("aria-hidden")).toBe("true");
  expect(span?.dataset.status).toBe("working");
  expect(span?.classList.contains("still")).toBe(true);
  unmount(glyph);
});
