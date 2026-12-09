import { flushSync, mount, unmount } from "svelte";
import { expect, it } from "vitest";
import { stillWorks } from "../agents/status";
import type { AgentStatus } from "../lib/protocol";
import StatusGlyph from "./StatusGlyph.svelte";
import {
  inBackground,
  isStill,
  STATUS_WORD,
  statusKind,
  taskInBackground,
  taskStatus,
  WORD,
  WORD_GLYPH,
  word,
  wordStatus,
} from "./status";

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

it("gives a task one of the fifteen words, what waits for the person first", () => {
  expect(Object.values(WORD)).toEqual([
    "Working",
    "Working",
    "Asks you",
    "Wants approval",
    "Ready for review",
    "Check failed",
    "Setup failed",
    "Failed",
    "Kept",
    "Discarded",
    "Nothing to review",
    "Stopped",
    "Queued",
    "Waits for your plan",
    "Tries again soon",
  ]);
  expect(Object.keys(WORD_GLYPH)).toEqual(Object.keys(WORD));
  // What waits decides, whatever the agent's state says.
  expect(word(at("waiting_for_approval"), null, "approval")).toBe("wants-approval");
  expect(word(at("working"), null, "question")).toBe("asks-you");
  expect(word(at("idle"), "open", "review")).toBe("ready-for-review");
  expect(word(at("idle"), "open", "failed")).toBe("check-failed");
  expect(word(at("idle"), "published", "failed")).toBe("check-failed");
  expect(word(at("failed"), null, "failed")).toBe("failed");
  // A part's copy that could not be set up waits for Retry or Start anyway, whatever the lead is doing.
  expect(word(at("preparing"), null, "failed", true)).toBe("setup-failed");
  // An idle task whose plan hit its usage limit goes on by itself; what waits for the person still wins.
  expect(word(at("idle"), null, null, false, true)).toBe("waits-for-plan");
  // A turn the busy service failed is tried again by itself.
  expect(word(at("idle"), null, null, false, "retry")).toBe("tries-again");
  expect(word(at("idle"), "open", "review", false, true)).toBe("ready-for-review");
  expect(word(at("working"), null, null, false, true)).toBe("working");
  expect(word(at("working"), null, "failed", true)).toBe("setup-failed");
  // Answered: the word changes before the agent's state does.
  expect(word(at("waiting_for_approval"), null, null)).toBe("working");
  expect(
    ["queued", "preparing", "starting", "working"].map((s) => word(at(s as AgentStatus["state"]), null, null)),
  ).toEqual(["queued", "working", "working", "working"]);
  const ended = (review: Parameters<typeof word>[1]) => word(at("idle"), review, null);
  expect([ended("approved"), ended("partly_approved"), ended("rejected"), ended(null), ended("open")]).toEqual([
    "kept",
    "kept",
    "discarded",
    "no-changes",
    "ready-for-review",
  ]);
  // Stopped is for a task the person stopped; a failure is Failed, and neither is a task that finished with nothing to review.
  expect(word(at("stopped"), null, null)).toBe("stopped");
  expect(word(at("failed"), null, null)).toBe("failed");
});

it("draws a decorative glyph that names its kind", () => {
  const target = document.createElement("div");
  const glyph = mount(StatusGlyph, {
    target,
    props: { kind: "working", still: true },
  });
  flushSync();
  const span = target.querySelector("span");
  expect(span?.getAttribute("aria-hidden")).toBe("true");
  expect(span?.dataset.status).toBe("working");
  expect(span?.classList.contains("still")).toBe(true);
  // A waiting task draws a clock (a hand inside the ring), never a ring that looks like a stopped spinner.
  expect(span?.querySelector("svg path")).not.toBeNull();
  unmount(glyph);
});

it("reads a turn the person stopped as stopped, not as finished", () => {
  const idle = { status: { state: "idle" } as AgentStatus };
  expect(word(wordStatus({ ...idle, turn_stopped: true }), null, null)).toBe("stopped");
  expect(word(wordStatus(idle), null, null)).toBe("no-changes");
  // Its changes still wait for review.
  expect(word(wordStatus({ ...idle, turn_stopped: true }), "open", null)).toBe("ready-for-review");
  expect(wordStatus({ status: { state: "working" }, turn_stopped: true })).toEqual({ state: "working" });
});

it("reads a turn that had finished when Ovra quit as finished, not as stopped", () => {
  const stopped = { status: { state: "stopped" } as AgentStatus };
  expect(word(wordStatus({ ...stopped, idle_at_quit: true }), null, null)).toBe("no-changes");
  expect(word(taskStatus([{ ...stopped, idle_at_quit: true }]), null, null)).toBe("no-changes");
  expect(word(wordStatus(stopped), null, null)).toBe("stopped");
});

it("keeps a task Working in background, never Kept or Ready, while work it left runs", () => {
  const job = {
    id: "b1",
    description: "Run the tests",
    kind: "command" as const,
    started_ms: 0,
  };
  const lead = { status: { state: "idle" } as AgentStatus, background: [job] };
  expect(inBackground(lead)).toBe(true);
  expect(word(wordStatus(lead), "approved", null, false, false, inBackground(lead))).toBe("background");
  expect(word(wordStatus(lead), "open", null, false, false, true)).toBe("background");
  expect(WORD.background).toBe("Working");
  // A part still at work on a turn is plain Working.
  const part = { status: { state: "working" } as AgentStatus };
  expect(taskStatus([lead, part])).toEqual({ state: "working" });
  expect(taskInBackground([lead, part])).toBe(false);
  expect(taskInBackground([lead])).toBe(true);
  // What waits for the person still comes first.
  expect(word(wordStatus(lead), null, "approval", false, false, true)).toBe("wants-approval");
});

it("does not count a watch the agent set as work: its turn reads as done", () => {
  const watch = {
    id: "w1",
    description: "Builds finished",
    kind: "watch" as const,
    started_ms: 0,
  };
  const lead = {
    status: { state: "idle" } as AgentStatus,
    background: [watch],
  };
  expect(inBackground(lead)).toBe(false);
  expect(taskStatus([lead])).toEqual({ state: "idle" });
  expect(stillWorks(lead)).toBe(false);
  const job = { ...watch, id: "b1", kind: "command" as const };
  expect(stillWorks({ ...lead, background: [watch, job] })).toBe(true);
});
