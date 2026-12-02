import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;

afterEach(() => {
  if (app) unmount(app);
  app = null;
  vi.useRealTimers();
  document.body.replaceChildren();
});

async function settle() {
  flushSync();
  for (let i = 0; i < 3; i++) await Promise.resolve();
  flushSync();
}

const line = () => document.querySelector("[data-testid=task-after]");
const press = (text: string) =>
  [...(line()?.querySelectorAll("button") ?? [])].find((b) => b.textContent?.trim() === text)?.click();

it("a task that follows another waits for its keep, and after a discard starts from the project or drops with Undo", async () => {
  vi.useFakeTimers();
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  const sessions = agentSessions(core);
  await core.call({ method: "orchestration.start", params: { project: "p1", prompt: "Add a parser", solo: true } });
  const next = await sessions.startAfter("p1", "Test the parser", "t1", "after_keep");
  expect(sessions.status(next)).toBe("Starting");
  core.status(next, { state: "queued" });
  await sessions.load("p1");
  // The row's own word says it waits for the keep.
  expect(sessions.status(next)).toBe("Starts after Keep");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: next } });
  await settle();
  expect(line()?.textContent?.replace(/\s+/g, " ").trim()).toContain("Starts once “Add a parser” is kept.");
  line()?.querySelector<HTMLButtonElement>(".link")?.click();
  expect(workspace.selected).toBe("s1");
  const buttons = () => [...(line()?.querySelectorAll("button.btn") ?? [])].map((b) => b.textContent?.trim());
  expect(buttons()).toEqual(["Start now from the project"]);

  // A task on top has work of its own: no button that would start it again and lose it.
  const task = core.tasks.find((t) => t.id === "t2");
  if (task) task.after_state = "keep_first";
  await sessions.load("p1");
  await settle();
  expect(line()?.textContent).toContain("keep that task first");
  expect(buttons()).toEqual([]);

  // The first task was discarded: Drop goes only when its Undo line does.
  if (task) task.after_state = "discarded";
  await sessions.load("p1");
  await settle();
  expect(line()?.textContent).toContain("“Add a parser” was discarded");
  press("Drop");
  await settle();
  expect(line()?.textContent).toContain("Dropped.");
  press("Undo");
  await settle();
  vi.advanceTimersByTime(10_000);
  expect(core.sent("orchestration.unlink")).toHaveLength(0);
  press("Drop");
  await settle();
  vi.advanceTimersByTime(6_000);
  await settle();
  expect(core.sent("orchestration.unlink").map((r) => r.params)).toEqual([{ task: "t2", drop: true }]);
  expect(line()).toBeNull();
});

it("a Drop pressed before the page leaves the task still drops that task, and only it", async () => {
  vi.useFakeTimers();
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  const sessions = agentSessions(core);
  await core.call({ method: "orchestration.start", params: { project: "p1", prompt: "Add a parser", solo: true } });
  const next = await sessions.startAfter("p1", "Test the parser", "t1", "after_keep");
  const task = core.tasks.find((t) => t.id === "t2");
  if (task) task.after_state = "discarded";
  await sessions.load("p1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: next } });
  await settle();
  press("Drop");
  await settle();
  unmount(app);
  app = null;
  await settle();
  expect(core.sent("orchestration.unlink").map((r) => r.params)).toEqual([{ task: "t2", drop: true }]);
  vi.advanceTimersByTime(10_000);
  expect(core.sent("orchestration.unlink")).toHaveLength(1);
});
