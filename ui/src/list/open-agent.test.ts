import { afterAll, afterEach, beforeEach, expect, it, vi } from "vitest";
import { agentPrefs } from "../agents/prefs.svelte";
import type { SessionRole } from "../agents/sessions.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { sidePick } from "../side/pick.svelte";
import { besideNow, flashIfOpen, openAgentIn } from "./open-agent";

let washed: string[] = [];

function panel(testid: string): HTMLElement {
  const el = document.body.appendChild(document.createElement("div"));
  el.dataset.testid = testid;
  return el;
}

// Files share one document: the stand-in goes when the file ends.
const animate = HTMLElement.prototype.animate;
afterAll(() => {
  HTMLElement.prototype.animate = animate;
});
// jsdom has no animate(): each wash records the panel it lies over.
HTMLElement.prototype.animate = vi.fn(function (this: HTMLElement) {
  washed.push(this.parentElement?.dataset.testid ?? "");
  return { addEventListener() {} } as unknown as Animation;
});

beforeEach(() => {
  washed = [];
  agentPrefs.agentsOpen = "beside";
  sidePick.part = null;
});
afterEach(() => {
  document.body.replaceChildren();
});

const roles = new Map<string, SessionRole>([
  ["a1", { kind: "worker", coordinator: "t1" } as SessionRole],
  ["a2", { kind: "worker", coordinator: "t1" } as SessionRole],
]);
const sessions = { roles };

it("washes the centre when its task is pressed again, and the side when its agent is", () => {
  panel("centre-place");
  const side = panel("side");
  side.appendChild(document.createElement("div")).dataset.testid = "part-chat";
  const workspace = new Workspace();
  workspace.openTask("t1");
  expect(flashIfOpen(workspace, sessions, "t1")).toBe(true);
  expect(washed).toEqual(["centre-place"]);

  sidePick.part = "a1";
  workspace.setSide({ open: true, tab: "parts", scope: "task" });
  expect(flashIfOpen(workspace, sessions, "a1")).toBe(true);
  expect(washed).toEqual(["centre-place", "side"]);
  // Another agent is not on screen: it opens as ever.
  expect(flashIfOpen(workspace, sessions, "a2")).toBe(false);
});

it("opens an agent its side still remembers once its task is no longer in the centre", () => {
  const workspace = new Workspace();
  workspace.openTask("t1");
  sidePick.part = "a1";
  workspace.setSide({ open: true, tab: "parts", scope: "task" });
  expect(besideNow(workspace, sessions)).toBe("a1");
  // On the Coordinator the side shows Files or Changes: the pick and the Parts tab are only remembered.
  workspace.openCoordinator();
  expect(besideNow(workspace, sessions)).toBe(null);
  expect(flashIfOpen(workspace, sessions, "a1")).toBe(false);
});

it("opens an agent beside its task or in the centre, and keeps that as where agents open", () => {
  const workspace = new Workspace();
  openAgentIn(workspace, { roles }, "a1", "middle");
  expect([workspace.selected, agentPrefs.agentsOpen]).toEqual(["a1", "middle"]);
  openAgentIn(workspace, { roles }, "a1", "beside");
  expect([workspace.selected, sidePick.part, workspace.side.open, workspace.side.tab, agentPrefs.agentsOpen]).toEqual([
    "t1",
    "a1",
    true,
    "parts",
    "beside",
  ]);
});
