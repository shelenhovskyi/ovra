import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { approvalQueue } from "../approvals/queue.svelte";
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

it("asks in the footer, then puts a focused result line where Allow was", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Upgrade sqlx", { state: "waiting_for_approval" });
  core.ask({
    id: "q1",
    session: "s1",
    project: "p1",
    tool: "Bash",
    input: { command: "cargo sqlx migrate run" },
    title: null,
  });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  await approvalQueue(core).load();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();

  const card = document.querySelector("[data-testid=task-approval]");
  expect(card?.querySelector(".ask")?.textContent?.trim()).toBe("Claude wants to run cargo sqlx migrate run");
  // The composer waits until the request is answered.
  expect(document.querySelector("#task-message")).toBeNull();
  const allow = [...(card?.querySelectorAll("button") ?? [])].find((b) => b.textContent === "Allow");
  allow?.click();
  await settle();

  expect(core.sent("permissions.answer").map((c) => c.params.decision)).toEqual(["allow"]);
  const box = document.querySelector("[data-testid=task-footer] .box");
  expect(box?.querySelector("button")).toBeNull();
  const result = box?.querySelector("[role=status]");
  expect(result?.textContent).toBe("Allowed.");
  expect(document.activeElement).toBe(result);
});
