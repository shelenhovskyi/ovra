import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { closeContextMenu, contextMenu } from "../menu/context-menu.svelte";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
const target = document.body.appendChild(document.createElement("div"));

// jsdom has no layout: the Coordinator field's height never changes there.
vi.stubGlobal(
  "ResizeObserver",
  class {
    observe() {}
    unobserve() {}
    disconnect() {}
  },
);

afterEach(() => {
  if (app) unmount(app);
  app = null;
  closeContextMenu();
});

async function settle() {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

const names = (column: string) =>
  [...target.querySelectorAll(`[data-column="${column}"] [data-card] .title`)].map((e) => e.textContent);

it("draws three columns, opens a card, walks a column by keys and settles an answered card in place", async () => {
  // Other files may leave sessions of p1 archived in this browser.
  localStorage.clear();
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login form", { state: "working" });
  core.addSession("p1", "Add a health check", { state: "working" });
  core.addSession("p1", "Bump the lockfile", { state: "waiting_for_approval" });
  core.pending.push({
    id: "q1",
    session: "s3",
    project: "p1",
    tool: "Bash",
    input: { command: "pnpm i" },
    title: null,
  });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();

  expect([...target.querySelectorAll(".board-host > section h2")].map((h) => h.textContent)).toEqual([
    "Needs you",
    "Working",
    "Finished",
  ]);
  expect(names("needs")).toEqual(["Bump the lockfile"]);
  expect(names("working")).toEqual(["Fix the login form", "Add a health check"]);
  // Next finds the waiting card; the count is the one list's.
  expect(target.querySelector('[data-need-lead="s3"]')?.textContent).toContain("Bump the lockfile");
  expect(target.querySelector('[data-column="needs"] .count')?.textContent).toBe("1");
  expect(target.querySelector('[data-column="working"] .agents')?.textContent).toBe("0 of 3 agents");

  // Arrows move inside a column; one card per column is in the Tab order.
  const working = [...target.querySelectorAll<HTMLElement>('[data-column="working"] [data-card]')];
  expect(working.map((c) => c.tabIndex)).toEqual([0, -1]);
  working[0]?.focus();
  working[0]?.dispatchEvent(new KeyboardEvent("keydown", { code: "ArrowDown", bubbles: true }));
  flushSync();
  expect(document.activeElement).toBe(working[1]);
  expect(working.map((c) => c.tabIndex)).toEqual([-1, 0]);

  // The menu of a working card offers Stop, not Archive.
  working[1]?.dispatchEvent(new KeyboardEvent("keydown", { code: "F10", shiftKey: true, bubbles: true }));
  flushSync();
  expect(contextMenu.open?.entries.map((e) => (e === "separator" ? e : e.label))).toEqual(["Open", "Stop"]);

  // Opening the waiting card: the sheet holds the board, so the answer settles it in place.
  target.querySelector<HTMLElement>('[data-column="needs"] [data-card]')?.click();
  flushSync();
  expect(workspace.place.sheet).toEqual({ kind: "task", session: "s3", tab: "conversation" });
  core.pending = [];
  core.emit({ type: "permissions.resolved", data: { id: "q1", decision: "allow" } });
  core.status("s3", { state: "working" });
  await settle();
  expect(names("needs")).toEqual(["Bump the lockfile"]);
  expect(target.querySelector('[data-column="needs"] .card')?.classList.contains("settled")).toBe(true);
  expect(target.querySelector('[data-column="needs"] .count')).toBeNull();
  expect(target.querySelector('[data-column="needs"] .line')?.textContent).toBe(
    "Answered · moves to Working when you leave",
  );

  workspace.closeSheet();
  await settle();
  expect(names("needs")).toEqual([]);
  expect(names("working")).toEqual(["Fix the login form", "Add a health check", "Bump the lockfile"]);
});
