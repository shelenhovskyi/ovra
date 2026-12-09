import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { coordinatorThread } from "../coordinator/thread.svelte";
import { handOffs } from "../home/hand-off.svelte";
import { change, review } from "../inbox/fake-review";
import { reviewInbox } from "../inbox/reviews.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { resetTaskReplies } from "../task/open-task.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;

afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.replaceChildren();
  // Reply drafts are kept per session id for the whole window: other files reuse the same ids.
  localStorage.removeItem("ovra.task.drafts");
  resetTaskReplies();
});

async function settle() {
  flushSync();
  await new Promise((resolve) => setImmediate(resolve));
  flushSync();
}

it("shows the task with its state, Stop and the side's button in the header, the composer in the dock, links back to the person's message and settles in place", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the export", { state: "working" });
  core.transcripts.set("s1", [{ kind: "user_text", text: "Fix the export", from: "person" }]);
  core.coordinator.set("p1", {
    entries: [
      { id: 1, at_ms: 1, kind: "you", text: "Fix the export" },
      { id: 2, at_ms: 2, kind: "started", reply_to: 1, task: "t1", session: "s1" },
    ],
    read: 2,
  });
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
  // It works in the person's folder, not a copy: the header says so.
  expect(centre?.querySelector("[data-testid=task-in-folder]")?.textContent).toBe("In your folder");
  expect(centre?.querySelector("[data-testid=centre-dock] #task-message")).not.toBeNull();
  // One Stop, in the header: the live line above the dock has none.
  expect(document.querySelectorAll("[data-testid=task-live] .stop")).toHaveLength(0);
  document.querySelector<HTMLButtonElement>("[data-testid=task-stop]")?.click();
  await settle();
  expect(core.sent("agents.interrupt")).toHaveLength(1);

  // Without changes yet the side's button opens the task's activity, and says when it is open.
  const side = () => document.querySelector<HTMLButtonElement>("[data-testid=centre-side]");
  expect(side()?.getAttribute("aria-label")).toBe("Activity, side panel");
  side()?.click();
  flushSync();
  expect(workspace.side).toMatchObject({ open: true, tab: "activity" });
  expect(side()?.getAttribute("aria-expanded")).toBe("true");
  // A split task's changes are its parts': the button counts them as the side does.
  sessions.roles.set("w1", { kind: "worker", coordinator: "s1" } as never);
  reviewInbox(core).items = [review("r1", { session: "w1", files: [change("a.ts"), change("b.ts")] })];
  flushSync();
  expect([side()?.getAttribute("aria-label"), side()?.textContent?.trim()]).toEqual(["Changes 2, side panel", "2"]);
  reviewInbox(core).items = [];
  sessions.roles.delete("w1");
  flushSync();

  // The chevron before the title opens the Coordinator conversation at the person's line.
  document.querySelector<HTMLButtonElement>("[data-testid=crumb-coordinator]")?.click();
  expect([workspace.selected, coordinatorThread(core).shown]).toEqual(["coordinator", 1]);
  workspace.openTask("s1");
  flushSync();

  // The task leaves the list: it stays on screen until the person leaves it.
  sessions.byId.delete("s1");
  flushSync();
  expect(document.querySelector("[data-testid=centre] h2")?.textContent?.trim()).toBe("Fix the export");
});

it("asks the core for the access rules and servers once, not at every step the agent takes", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the export", { state: "working" });
  core.transcripts.set("s1", [{ kind: "user_text", text: "Fix the export", from: "person" }]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  workspace.openTask("s1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();
  const asked = () => [core.sent("policy.get").length, core.sent("servers.list").length];
  const before = asked();
  expect(before.every((n) => n > 0)).toBe(true);
  for (const command of ["ls", "pnpm test", "git diff"]) {
    core.emit({
      type: "agents.activity",
      data: { session: "s1", activity: { name: "Bash", call: { kind: "execute", command } } },
    });
    core.status("s1", { state: "working" });
    await settle();
  }
  expect(asked()).toEqual(before);
});

it("says Writing in the live line while the agent streams its answer", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the export", { state: "working" });
  core.transcripts.set("s1", [{ kind: "user_text", text: "Fix the export", from: "person" }]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  workspace.openTask("s1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();
  core.emit({ type: "agents.text_delta", data: { session: "s1", text: "The export", seq: 1 } });
  await settle();
  expect(document.querySelector("[data-testid=task-live]")?.textContent).toContain("Writing");
});

it("offers Go back to here under the person's message of a task in the folder", async () => {
  const core = new FakeAgentCore();
  const info = core.addSession("p1", "Write one", { state: "idle" });
  info.mode = "direct";
  core.transcripts.set("s1", [
    { kind: "user_text", text: "Write one", from: "person" },
    { kind: "assistant_text", text: "Done." },
  ]);
  core.checkpoints = [{ turn: 1, at_ms: 1, message: "Write one", files_changed: 1 }];
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  workspace.openTask("s1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();
  await settle();
  expect(core.sent("agents.checkpoints").length).toBeGreaterThan(0);
  expect(document.body.textContent).toContain("Go back to here");
});

it("after Go back to here, shows the message put back in the composer, also under a result's decision", async () => {
  const { review } = await import("../inbox/fake-review");
  const { reviewInbox } = await import("../inbox/reviews.svelte");
  const core = new FakeAgentCore();
  const info = core.addSession("p1", "Write one", { state: "idle" });
  info.mode = "direct";
  core.transcripts.set("s1", [
    { kind: "user_text", text: "Write one", from: "person" },
    { kind: "assistant_text", text: "Done." },
  ]);
  core.checkpoints = [{ turn: 1, at_ms: 1, message: "Write one", files_changed: 1 }];
  core.reviews = [review("r1", { session: "s1", project: "p1" })];
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  await reviewInbox(core).show("p1");
  workspace.openTask("s1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();
  await settle();
  // The field stays under the decision (owner, 2026-12-04): the person may talk before deciding.
  expect(document.querySelector<HTMLTextAreaElement>("#task-message")?.value).toBe("");
  [...document.querySelectorAll<HTMLButtonElement>("button")]
    .find((b) => b.textContent?.includes("Go back to here"))
    ?.click();
  await settle();
  await settle();
  const field = document.querySelector<HTMLTextAreaElement>("#task-message");
  expect(field?.value).toBe("Write one");
  // The draft is kept for the whole window: empty it, or the next file's task s1 starts with it.
  if (field) {
    field.value = "";
    field.dispatchEvent(new Event("input", { bubbles: true }));
  }
  await settle();
});

it("marks nothing on a task that works in its own copy", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the export", { state: "working" }).mode = "isolated";
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  workspace.openTask("s1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();
  expect(document.querySelector("[data-testid=centre] h2")?.textContent?.trim()).toBe("Fix the export");
  expect(document.querySelector("[data-testid=task-in-folder]")).toBeNull();
});

it("marks a task at Bypass in red in its header, and the mark opens its access", async () => {
  const core = new FakeAgentCore();
  const info = core.addSession("p1", "Fix the export", { state: "working" });
  info.mode = "isolated";
  info.access = "bypass";
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  workspace.openTask("s1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();
  const mark = document.querySelector<HTMLButtonElement>("[data-testid=task-bypass]");
  expect(mark?.textContent).toBe("Bypass");
  expect(mark?.title).toBe("Nothing asks in this task. Change its access");
});

it("marks nothing on a task's lead: it runs in the folder, its parts change copies", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Write the notes", { state: "idle" }).mode = "direct";
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  const sessions = agentSessions(core);
  await sessions.show("p1");
  sessions.roles.set("s1", { kind: "coordinator", task: "t1" });
  workspace.openTask("s1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();
  expect(document.querySelector("[data-testid=centre] h2")?.textContent?.trim()).toBe("Write the notes");
  expect(document.querySelector("[data-testid=task-in-folder]")).toBeNull();
});

it("says where a request runs: the person's own folder, or the task's copy", async () => {
  const core = new FakeAgentCore();
  const info = core.addSession("p1", "Fix the export", { state: "working" });
  core.transcripts.set("s1", [{ kind: "user_text", text: "Fix the export", from: "person" }]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  const sessions = agentSessions(core);
  await sessions.show("p1");
  workspace.openTask("s1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();
  core.ask({ id: "perm1", session: "s1", project: "p1", tool: "Bash", input: { command: "ls" }, title: null });
  await settle();
  const runs = () => document.querySelector("[data-testid=approval-runs]")?.textContent;
  expect(runs()).toBe("in your folder demo");
  sessions.byId.set("s1", { ...info, mode: "isolated" });
  await settle();
  expect(runs()).toBe("in its copy of demo");
  // A research task reads the person's own checkout, not a copy.
  sessions.byId.set("s1", { ...info, mode: "research" });
  await settle();
  expect(runs()).toBe("in your folder demo, reading only");
});

it("leaves what waits to the box that answers it: the header says it to screen readers only", async () => {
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
  const state = () => document.querySelector("[data-testid=task-state]");
  expect(state()?.classList.contains("visually-hidden")).toBe(false);
  core.ask({ id: "perm1", session: "s1", project: "p1", tool: "Bash", input: { command: "ls" }, title: null });
  await settle();
  expect(document.querySelector("[data-testid=approval-box]")).not.toBeNull();
  expect(state()?.classList.contains("visually-hidden")).toBe(true);
  expect(state()?.textContent).toContain("Wants approval");
});

it("starts the next request cut again in the same box, after the last was shown whole", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the export", { state: "working" });
  core.transcripts.set("s1", [{ kind: "user_text", text: "Fix the export", from: "person" }]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  workspace.openTask("s1");
  const tall = vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockReturnValue(148);
  const high = vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(104);
  try {
    app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
    await settle();
    const ask = (id: string, command: string) =>
      core.ask({ id, session: "s1", project: "p1", tool: "Bash", input: { command }, title: null });
    ask("q1", "curl a\nb\nc\nd\ne");
    await settle();
    const more = () => document.querySelector<HTMLButtonElement>("[data-testid=approval-whole]");
    more()?.click();
    await settle();
    expect(more()?.textContent).toBe("Show less");
    core.emit({ type: "permissions.resolved", data: { id: "q1", decision: "allow" } });
    ask("q2", "wget x\ny\nz\nw\nv");
    await settle();
    expect(more()?.textContent).toBe("Show all");
  } finally {
    tall.mockRestore();
    high.mockRestore();
  }
});

it("offers Try it in the dock while the task's changes wait for a decision, when its project defines a server", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the typo", { state: "idle" });
  const call = core.call.bind(core);
  const asked: unknown[] = [];
  core.call = (async (request) => {
    if (request.method === "servers.list") {
      asked.push(request.params);
      const definitions = [{ name: "web", command: ["pnpm", "dev"], port: 5173 }];
      return { type: "servers.list", data: { definitions, servers: [], error: null } };
    }
    if (request.method === "browser.status") return { type: "browser.status", data: { state: "available" } };
    return call(request);
  }) as typeof core.call;
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  workspace.openTask("s1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();
  const tryIt = () => document.querySelector("[data-testid=centre-dock] [data-testid=try-it]");
  expect(tryIt()).toBeNull();

  reviewInbox(core).items = [review("r1", { session: "s1", files: [change("README.md")] })];
  await settle();
  expect(tryIt()?.textContent).toContain("Opens web with these changes");
  expect(asked).toContainEqual({ project: "p1", work_dir: "s1" });

  // Decided: the dock has no Try it.
  reviewInbox(core).items = [];
  await settle();
  expect(tryIt()).toBeNull();
});

it("leads a part's page back to its task with one chevron", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the export", { state: "working" });
  core.addSession("p1", "fix-csv", { state: "working" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  const sessions = agentSessions(core);
  await sessions.show("p1");
  sessions.roles.set("s2", { kind: "worker", coordinator: "s1" } as never);
  workspace.openTask("s2");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s2" } });
  await settle();

  // One chevron back, to the nearest step up: the part's task, then the Coordinator.
  const back = () =>
    [...document.querySelectorAll("nav[aria-label=Breadcrumb] button")].map((b) => b.getAttribute("aria-label"));
  expect(back()).toEqual(["Back to Fix the export"]);
  document.querySelector<HTMLButtonElement>("[data-testid=crumb-task]")?.click();
  expect(workspace.selected).toBe("s1");
  // Its own way to the Coordinator is the task's chevron, not a second crumb here.
  expect(document.querySelector("[data-testid=crumb-coordinator]")).toBeNull();
});

it("stands Undo beside Discarded in the header, where Discard's line says it is", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the typo", { state: "idle" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  workspace.openTask("s1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  reviewInbox(core).items = [review("r1", { session: "s1", mode: "isolated", state: "rejected", can_undo: true })];
  await settle();
  const header = document.querySelector("[data-testid=centre]");
  expect(header?.querySelector("[data-testid=task-state]")?.textContent).toContain("Discarded");
  expect(header?.querySelector("[data-testid=review-undo]")?.textContent).toBe("Undo");
  // Start again beside it: the new-task box opens with the task's ask and how it ran.
  header?.querySelector<HTMLElement>("[data-testid=review-start-again]")?.click();
  await settle();
  expect(handOffs.waiting).toMatchObject({ text: "Fix the typo", how: "folder", agent: "claude", context: [] });
  handOffs.waiting = null;
  // Its day is over: nothing to undo, no button.
  reviewInbox(core).items = [review("r1", { session: "s1", mode: "isolated", state: "rejected", can_undo: false })];
  await settle();
  expect(header?.querySelector("[data-testid=review-undo]")).toBeNull();
});

it("puts the title on its own row and the state with Undo under it; Commit… waits in More", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the typo", { state: "idle" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  workspace.openTask("s1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  reviewInbox(core).items = [
    review("r1", { session: "s1", mode: "isolated", state: "approved", auto_kept: true, can_undo_keep: true }),
  ];
  await settle();
  const row = document.querySelector("[data-testid=centre-meta]");
  expect(row?.querySelector("h2")).toBeNull();
  expect(row?.querySelector("[data-testid=task-state]")?.textContent).toContain("Kept automatically");
  expect(row?.querySelector("[data-testid=review-undo]")?.textContent).toBe("Undo");
  expect(document.querySelector("[data-testid=review-commit]")).toBeNull();
});

it("names the step at hand in the header while the task works: one line, one turning ring, the plan opens from it", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the export", { state: "working" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  const sessions = agentSessions(core);
  await sessions.show("p1");
  const steps = [
    { text: "Find the bug", state: "now" as const },
    { text: "Fix it", state: "next" as const },
  ];
  sessions.roles.set("s1", { kind: "coordinator", task: "t1", steps });
  workspace.openTask("s1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();

  const state = () => document.querySelector("[data-testid=task-state]");
  expect(state()?.textContent?.replace(/\s+/g, " ")).toContain("Find the bug");
  expect(state()?.textContent).toContain("0 of 2");
  expect(document.querySelectorAll("[data-testid=centre] .glyph.working:not(.still)")).toHaveLength(1);
  // Folded, the plan has no line of its own under the header.
  expect(document.querySelector("[data-testid=task-steps]")).toBeNull();
  const fold = state()?.querySelector<HTMLButtonElement>("[data-testid=task-steps-fold]");
  fold?.click();
  await settle();
  const list = document.querySelector("[data-testid=task-steps] ol");
  expect(list?.id).toBe(fold?.getAttribute("aria-controls"));
  expect(document.querySelectorAll("[data-testid=centre] .glyph.working:not(.still)")).toHaveLength(1);
  // Opened, the ring turns on the step's row and the header keeps the word and the count (owner, 2026-12-08).
  expect(list?.querySelector("li[data-state=now] .glyph.working:not(.still)")).not.toBeNull();
  expect(state()?.querySelector(".glyph")).toBeNull();
  expect(state()?.querySelector(".text")?.textContent).toBe("Working");
  expect(state()?.textContent).toContain("0 of 2");

  // Stopped, the header says so and the plan keeps its own line.
  const lead = sessions.byId.get("s1");
  if (!lead) throw new Error("no lead");
  sessions.byId.set("s1", { ...lead, status: { state: "stopped" } });
  await settle();
  expect(state()?.textContent).not.toContain("Find the bug");
  expect(document.querySelector("[data-testid=task-steps] [data-testid=task-steps-fold]")).not.toBeNull();
});

it("names a plan of one step in the header with nothing to open, and the next step between steps", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the export", { state: "working" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  const sessions = agentSessions(core);
  await sessions.show("p1");
  sessions.roles.set("s1", { kind: "coordinator", task: "t1", steps: [{ text: "Find the bug", state: "now" }] });
  workspace.openTask("s1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();
  const state = () => document.querySelector("[data-testid=task-state]");
  expect(state()?.textContent).toContain("Find the bug");
  expect(state()?.textContent).not.toContain(" of ");
  expect(document.querySelector("[data-testid=task-steps-fold]")).toBeNull();
  expect(document.querySelector("[data-testid=task-steps]")).toBeNull();
  const rings = () => document.querySelectorAll("[data-testid=centre] .glyph.working:not(.still)");
  expect(rings()).toHaveLength(1);

  sessions.roles.set("s1", {
    kind: "coordinator",
    task: "t1",
    steps: [
      { text: "Find the bug", state: "done" },
      { text: "Fix it", state: "next" },
    ],
  });
  await settle();
  // Between steps the header names the next one: one line, not "Working" over the plan's own line (owner, 2026-12-08).
  expect(state()?.textContent).toContain("Fix it");
  expect(state()?.textContent).toContain("1 of 2");
  expect(document.querySelector("[data-testid=task-steps] [data-testid=task-steps-fold]")).toBeNull();
  expect(rings()).toHaveLength(1);
});

it("names the step while the task works on what it left running: no Working line over the plan", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Measure the build", { state: "idle" });
  lead.background = [{ id: "b1", description: "Run the build", kind: "command", started_ms: 0 }];
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  const sessions = agentSessions(core);
  await sessions.show("p1");
  sessions.roles.set("s1", {
    kind: "coordinator",
    task: "t1",
    steps: [
      { text: "Measure one build", state: "next" },
      { text: "Clean up", state: "next" },
    ],
  });
  workspace.openTask("s1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();
  const state = document.querySelector("[data-testid=task-state]");
  expect(state?.textContent).toContain("Measure one build");
  expect(state?.textContent).toContain("0 of 2");
  expect(document.querySelector("[data-testid=task-steps] [data-testid=task-steps-fold]")).toBeNull();
});
