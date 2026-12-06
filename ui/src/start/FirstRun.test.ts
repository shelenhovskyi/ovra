import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import type { Project, Request } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

const NEW: Project = { id: "p2", name: "shop", root: "/home/you/shop", last_opened_ms: 1, trusted: false };
let cleanup: (() => void)[] = [];

afterEach(() => {
  for (const off of cleanup) off();
  cleanup = [];
});

async function settle(): Promise<void> {
  for (let i = 0; i < 6; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

/** The first run over a fake core whose folder dialog picks `/home/you/shop`. */
async function show(known: Project[]) {
  const core = new FakeAgentCore();
  core.projects = known;
  const transport: Transport = {
    call: ((request: Request) =>
      request.method === "projects.add" || request.method === "projects.open"
        ? Promise.resolve({ type: "projects.project", data: NEW })
        : core.call(request)) as Transport["call"],
    onEvent: (listener) => core.onEvent(listener),
    pickFolder: async () => NEW.root,
  };
  const workspace = new Workspace();
  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(TestHost, { target, props: { transport, workspace } });
  cleanup.push(() => {
    unmount(app);
    target.remove();
  });
  await settle();
  const step = (name: string) => target.querySelector<HTMLElement>(`[data-testid=step-${name}]`);
  const pick = async () => {
    target.querySelector<HTMLButtonElement>("[data-pick]")?.click();
    await settle();
  };
  return { core, workspace, step, pick };
}

it("says who bills, takes a new folder and starts the first task in it", async () => {
  const { core, workspace, step, pick } = await show([]);
  expect(step("agent")?.textContent).toContain("Claude is ready");
  // Who bills is the ready line's tooltip; Settings > Agents says it too (ADR 0006).
  expect(step("agent")?.querySelector(".note")?.getAttribute("title")).toMatch(
    /Usage counts against your Claude plan's limits\.|Billed to your own account\./,
  );
  // A ready agent is one line, no card with a heading; the page starts at the folder.
  expect(step("agent")?.querySelector("h2")).toBeNull();
  expect(step("folder")?.getAttribute("aria-current")).toBe("step");
  // The first task's step comes once there is a folder to run it in.
  expect(step("task")).toBeNull();

  await pick();
  expect(workspace.project).toBeNull();
  expect(step("folder")?.textContent?.trim()).toBe("shop");
  expect(step("folder")?.querySelector(".note")?.getAttribute("title")).toBe("/home/you/shop");
  const field = step("task")?.querySelector("textarea");
  expect(field?.placeholder).toBe("e.g. Add a health check to the API");
  expect(document.activeElement).toBe(field);
  const start = step("task")?.querySelector<HTMLButtonElement>("[data-testid=first-start]");
  expect(start?.disabled).toBe(true);
  if (field) {
    field.value = "Add a health check";
    field.dispatchEvent(new Event("input"));
  }
  // Shift+Enter is a new line; Enter starts, as in the Coordinator box.
  field?.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", shiftKey: true, bubbles: true }));
  await settle();
  expect(core.sent("orchestration.start")).toEqual([]);
  field?.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", bubbles: true }));
  await settle();
  expect(core.sent("orchestration.start").map((c) => c.params)).toEqual([
    { project: "p2", prompt: "Add a health check", from_coordinator: true },
  ]);
  expect(workspace.project?.id).toBe("p2");
});

it("opens the board at once for a person who has projects already", async () => {
  const { core, workspace, pick } = await show([{ ...NEW, id: "p1", name: "demo" }]);
  await pick();
  expect(workspace.project?.id).toBe("p2");
  expect(core.sent("orchestration.start")).toEqual([]);
});
