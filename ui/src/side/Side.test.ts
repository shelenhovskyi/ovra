import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { agentSessions } from "../agents/sessions.svelte";
import { change, review } from "../inbox/fake-review";
import { reviewInbox } from "../inbox/reviews.svelte";
import { listCommands } from "../keys/commands";
import type { SessionInfo } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import { changeCount, changedSessions, KEPT, loadSides, saveSides, sideTabs } from "./model";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  localStorage.clear();
});

it("counts a task's changed files, hides Activity on the Coordinator page and keeps the newest sides", () => {
  const items = [review("r1", { session: "t", files: [change("a.ts"), change("b.ts")] })];
  expect(changeCount(["t"], items)).toBe(2);
  expect(changedSessions(["p", "t", "u"], items)).toEqual(["t"]);
  expect(changeCount(["other"], items)).toBe(0);
  expect(sideTabs("coordinator").map((t) => t.id)).not.toContain("activity");
  expect(sideTabs("t").map((t) => t.id)).toContain("activity");

  const side = { open: true, tab: "files", scope: "task", width: "side" } as const;
  const many = Object.fromEntries(Array.from({ length: KEPT + 5 }, (_, i) => [`s${i}`, side]));
  saveSides({ ...many, bad: side });
  const kept = loadSides();
  expect(Object.keys(kept)).toHaveLength(KEPT);
  expect(kept.bad).toEqual(side);
  expect(kept.s0).toBeUndefined();
  localStorage.setItem("ovra.sides", JSON.stringify({ x: { open: "yes" }, y: side }));
  expect(Object.keys(loadSides())).toEqual(["y"]);
});

it("stays closed until toggled, shows a task's changes with their count, and lays Half over the window without re-laying the slot", () => {
  const transport: Transport = {
    call: (() => new Promise(() => {})) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  reviewInbox(transport).items = [review("r1", { session: "t1", files: [change("src/a.ts"), change("src/b.ts")] })];
  agentSessions(transport).byId.set("t1", {
    id: "t1",
    project: "p1",
    title: "Export invoices",
    status: { state: "working" },
  } as unknown as SessionInfo);
  const workspace = new Workspace();
  workspace.openTask("t1");
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  flushSync();
  expect(target.querySelector("[data-testid=side]")).toBeNull();

  void listCommands()
    .find((c) => c.id === "side.toggle")
    ?.run();
  flushSync();
  const changes = target.querySelector("[data-testid=side-tab-changes]");
  expect(changes?.getAttribute("aria-selected")).toBe("true");
  expect(changes?.textContent).toBe("Changes2");
  expect(target.querySelector("[data-testid=review-tab]")).not.toBeNull();

  const half = [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === "Half");
  half?.click();
  flushSync();
  expect(target.querySelector("[data-testid=side]")).not.toBeNull();
  expect(target.querySelector("[data-testid=side-over]")?.getAttribute("aria-label")).toBe("Export invoices: Changes");
  expect(target.querySelector("[data-testid=side] [data-testid=side-body]")).toBeNull();

  workspace.stepBackSide();
  flushSync();
  expect(target.querySelector("[data-testid=side-over]")).toBeNull();
  expect(JSON.parse(localStorage.getItem("ovra.sides") ?? "{}").t1).toMatchObject({ open: true, width: "side" });
  workspace.openCoordinator();
  flushSync();
  expect(target.querySelector("[data-testid=side]")).toBeNull();
  target.remove();
});
