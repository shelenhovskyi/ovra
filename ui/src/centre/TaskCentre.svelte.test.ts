import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;

afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.replaceChildren();
});

async function settle() {
  flushSync();
  await new Promise((resolve) => setImmediate(resolve));
  flushSync();
}

it("shows the task with its state, Stop and the side's button in the header, the composer in the dock, and settles in place", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the export", { state: "working" });
  core.transcripts.set("s1", [{ kind: "user_text", text: "Fix the export", from: "person" }]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  const sessions = agentSessions(core);
  await sessions.show("p1");
  workspace.openTask("s1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();

  const centre = document.querySelector("[data-testid=centre]");
  expect(centre?.querySelector("h2")?.textContent?.trim()).toBe("Fix the export");
  expect(centre?.getAttribute("aria-labelledby")).toBe(centre?.querySelector("h2")?.id);
  expect(centre?.querySelector("[data-testid=task-state]")?.textContent).toContain("Working");
  expect(centre?.querySelector("[data-testid=centre-dock] #task-message")).not.toBeNull();
  // One Stop, in the header: the live line above the dock has none.
  expect(document.querySelectorAll("[data-testid=task-live] .stop")).toHaveLength(0);
  document.querySelector<HTMLButtonElement>("[data-testid=task-stop]")?.click();
  await settle();
  expect(core.sent("agents.interrupt")).toHaveLength(1);

  // Without changes yet the side's button opens the task's activity, and says when it is open.
  const side = () => document.querySelector<HTMLButtonElement>("[data-testid=centre-side]");
  expect(side()?.textContent?.trim()).toBe("Activity");
  side()?.click();
  flushSync();
  expect(workspace.side).toMatchObject({ open: true, tab: "activity" });
  expect(side()?.getAttribute("aria-expanded")).toBe("true");

  // The task leaves the list: it stays on screen until the person leaves it.
  sessions.byId.delete("s1");
  flushSync();
  expect(document.querySelector("[data-testid=centre] h2")?.textContent?.trim()).toBe("Fix the export");
});
