import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { contextMenu } from "../menu/context-menu.svelte";
import { resetOpenProjects } from "../shell/open-projects.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { laterFold } from "./later.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
const target = document.body.appendChild(document.createElement("div"));

afterEach(() => {
  if (app) unmount(app);
  app = null;
  localStorage.clear();
  resetOpenProjects();
  laterFold.reset();
  contextMenu.open = null;
});

async function settle() {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

const text = (selector: string) => [...target.querySelectorAll(selector)].map((e) => e.textContent?.trim());

function pick(label: string) {
  const entry = contextMenu.open?.entries.find((e) => e !== "separator" && e.label === label);
  if (entry && entry !== "separator") void entry.run();
}

it("folds what is kept for later under the tasks, starts, drops with Undo and reorders it", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login form", { state: "working" });
  core.keepLater("p1", "Dark mode for the paywall");
  core.keepLater("p1", "Tests for the share sheet", "Only the iPhone layout", {
    kind: "task",
    task: "t1",
    title: "Share button",
  });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();

  // Folded until opened: one row says how many.
  const fold = target.querySelector<HTMLElement>('[data-row="later:p1"]');
  expect(fold?.textContent?.trim()).toBe("Later · 2");
  expect(fold?.getAttribute("aria-expanded")).toBe("false");
  expect(target.querySelector(".later .title")).toBeNull();
  fold?.click();
  await settle();
  expect(text(".later .title")).toEqual(["Dark mode for the paywall", "Tests for the share sheet"]);
  // Where it came from shows only when it is not the person's own.
  expect(text(".later .from")).toEqual(["Share button"]);
  expect(target.querySelectorAll<HTMLElement>(".later .item")[1]?.title).toContain("Only the iPhone layout");
  expect(laterFold.isOpen("p1")).toBe(true);

  // The menu: Start, Rename, Move to top, Drop.
  target.querySelectorAll<HTMLElement>(".later .item")[1]?.click();
  expect(contextMenu.open?.entries.map((e) => (e === "separator" ? e : e.label))).toEqual([
    "Start",
    "Rename…",
    "Move to top",
    "separator",
    "Drop",
  ]);
  pick("Move to top");
  await settle();
  expect(text(".later .title")).toEqual(["Tests for the share sheet", "Dark mode for the paywall"]);

  // Drop at once, with Undo where the row was.
  target.querySelectorAll<HTMLElement>(".later .item")[1]?.click();
  pick("Drop");
  await settle();
  expect(text(".later .title")).toEqual(["Tests for the share sheet"]);
  expect(target.querySelector(".later .undo")?.textContent).toContain("Dropped “Dark mode for the paywall”.");
  target.querySelector<HTMLElement>(".later .undo button")?.click();
  await settle();
  expect(text(".later .title")).toEqual(["Tests for the share sheet", "Dark mode for the paywall"]);

  // Start: the item leaves Later and its task starts.
  target.querySelector<HTMLElement>(".later .go")?.click();
  await settle();
  expect(core.sent("coordinator.later_start")[0]?.params).toEqual({ project: "p1", id: 2 });
  expect(text(".later .title")).toEqual(["Dark mode for the paywall"]);
  expect(text("[data-row] .title")).toContain("Tests for the share sheet");
});

it("shows no Later fold when nothing is kept", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login form", { state: "working" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  expect(target.querySelector('[data-testid="later"]')).toBeNull();
});
