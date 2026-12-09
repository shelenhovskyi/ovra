import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { agentPrefs } from "../agents/prefs.svelte";
import type { SessionRole } from "../agents/sessions.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { sidePick } from "../side/pick.svelte";
import { besideNow, flashIfOpen, openAgentIn } from "./open-agent";

let washed: string[] = [];

function panel(testid: string): HTMLElement {
  const el = document.body.appendChild(document.createElement("div"));
  el.dataset.testid = testid;
  el.animate = vi.fn(() => {
    washed.push(testid);
    return {} as Animation;
  });
  return el;
}

beforeEach(() => {
  washed = [];
  document.documentElement.style.setProperty("--dur-3", "240ms");
  agentPrefs.agentsOpen = "beside";
  sidePick.part = null;
  sidePick.centre = null;
});
afterEach(() => {
  document.body.replaceChildren();
  // Files share one document: a duration left behind turns motion on for the next (jsdom has no animate()).
  document.documentElement.style.removeProperty("--dur-3");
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

it("does not wash when the person asked for less motion", () => {
  panel("centre-place");
  document.documentElement.style.setProperty("--dur-3", "0ms");
  const workspace = new Workspace();
  workspace.openTask("t1");
  expect(flashIfOpen(workspace, sessions, "t1")).toBe(true);
  expect(washed).toEqual([]);
});

it("opens an agent beside its task or in the centre this once", () => {
  const workspace = new Workspace();
  openAgentIn(workspace, { roles }, "a1", "beside");
  expect([workspace.selected, sidePick.part, workspace.side.open, workspace.side.tab]).toEqual([
    "t1",
    "a1",
    true,
    "parts",
  ]);
  openAgentIn(workspace, { roles }, "a1", "middle");
  expect([workspace.selected, sidePick.centre]).toEqual(["a1", "a1"]);
});
