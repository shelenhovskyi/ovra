import { expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { AgentSessions } from "../agents/sessions.svelte";
import type { Project, Task } from "../lib/protocol";
import { ServedElsewhere } from "./served.svelte";

const project = (id: string, name: string): Project => ({
  id,
  name,
  root: `/${name}`,
  last_opened_ms: null,
  trusted: false,
});

const solo = (id: string, project: string, session: string, serves?: Task["serves"]): Task => ({
  id,
  project,
  coordinator: null,
  workers: [{ session, name: "agent", branch: `ovra/${id}/agent`, worktree: `/wt/${id}`, kept: null }],
  limits: { max_workers: 1, budget_micro_usd: null },
  spent_micro_usd: 0,
  ...(serves ? { serves } : {}),
});

/** Until the reads the watcher started settle. */
const settled = () => new Promise((done) => setTimeout(done, 0));

it("reads a project that is no block once it runs a task for a block's task, and names it", async () => {
  // The window shows the template; the lead started a task in spark-docs, which the person never opened.
  const core = new FakeAgentCore();
  core.projects = [project("tpl", "ai-dev-process-template"), project("docs", "spark-docs"), project("ios", "ios")];
  const lead = core.addSession("tpl", "Gather the process", { state: "working" });
  const helper = core.addSession("docs", "Research the docs", { state: "working" });
  core.addSession("ios", "Unrelated", { state: "idle" });
  core.tasks = [solo("t1", "tpl", lead.id), solo("t1", "docs", helper.id, { project: "tpl", task: "t1" })];
  core.tasks.push(solo("t2", "ios", "s3"));
  const sessions = new AgentSessions(core);
  await sessions.load("tpl");
  const served = new ServedElsewhere(core, sessions);
  const stop = served.watch();
  await settled();
  await settled();

  expect(sessions.knows("docs")).toBe(true);
  // A project whose tasks serve nobody is not read for this.
  expect(sessions.knows("ios")).toBe(false);
  expect(served.outside(new Set(["tpl"]))).toEqual(["docs"]);
  expect(served.name("docs")).toBe("spark-docs");
  // Once its project is a block, it is drawn from there.
  expect(served.outside(new Set(["tpl", "docs"]))).toEqual([]);
  // Nothing of it serves a project that is no block.
  expect(served.outside(new Set(["ios"]))).toEqual([]);
  stop();
});

it("reads the project a task was just started in when its tasks change", async () => {
  const core = new FakeAgentCore();
  core.projects = [project("tpl", "ai-dev-process-template")];
  const lead = core.addSession("tpl", "Gather the process", { state: "working" });
  core.tasks = [solo("t1", "tpl", lead.id)];
  const sessions = new AgentSessions(core);
  await sessions.load("tpl");
  const served = new ServedElsewhere(core, sessions);
  const stop = served.watch();
  await settled();

  // The folder opens as a project and the task starts there.
  core.projects.push(project("docs", "spark-docs"));
  const helper = core.addSession("docs", "Research the docs", { state: "working" });
  core.tasks.push(solo("t1", "docs", helper.id, { project: "tpl", task: "t1" }));
  core.emit({ type: "projects.changed", data: { open: ["tpl"] } });
  await settled();
  await settled();
  expect(served.outside(new Set(["tpl"]))).toEqual(["docs"]);
  expect(served.name("docs")).toBe("spark-docs");
  stop();
});
