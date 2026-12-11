import { flushSync } from "svelte";
import { afterEach, beforeEach, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { intoProjectOf, towardProject } from "./project";

let stop: (() => void) | null = null;

beforeEach(() => localStorage.clear());
afterEach(() => {
  stop?.();
  stop = null;
});

/** Each project and open row the window settles on, as the list draws it after each change. */
function watch(workspace: Workspace): string[] {
  const seen: string[] = [];
  stop = $effect.root(() => {
    $effect(() => {
      seen.push(`${workspace.project?.id}:${workspace.selected}`);
    });
  });
  flushSync();
  return seen;
}

async function twoProjects() {
  const core = new FakeAgentCore();
  core.projects.push({ id: "p2", name: "shop", root: "/shop", last_opened_ms: null, trusted: false });
  core.addSession("p1", "Fix the typo", { state: "idle" });
  core.addSession("p2", "Upgrade sqlx", { state: "idle" });
  await agentSessions(core).show("p1");
  await agentSessions(core).show("p2");
  const workspace = new Workspace();
  workspace.project = core.projects[0] ?? null;
  workspace.openTask("s1");
  return { core, workspace };
}

it("a task of another project opens with its project, in one step: never that project with the row left", async () => {
  const { core, workspace } = await twoProjects();
  const seen = watch(workspace);
  await intoProjectOf(core, workspace, "s2", () => workspace.openTask("s2"));
  flushSync();
  expect(seen).toEqual(["p1:s1", "p2:s2"]);
});

it("what opens opens where the window is when the project is the same or does not open", async () => {
  const { core, workspace } = await twoProjects();
  const seen = watch(workspace);
  expect(await towardProject(core, workspace, "gone", () => workspace.openCoordinator())).toBe(false);
  flushSync();
  expect(seen).toEqual(["p1:s1", "p1:coordinator"]);
  expect(await towardProject(core, workspace, "p1", () => workspace.openTask("s1"))).toBe(true);
  flushSync();
  expect(seen).toEqual(["p1:s1", "p1:coordinator", "p1:s1"]);
});
