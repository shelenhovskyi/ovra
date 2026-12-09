import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeAll, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { claudeCall } from "../approvals/claude-calls";
import type { AgentMessage } from "../lib/protocol";
import { Workspace } from "../shell/workspace.svelte";
import { resetTaskReplies } from "./open-task.svelte";
import TestHost from "./TestHost.svelte";

// Reply drafts are kept for the whole window; files that ran before this one
// in the same worker (a `just gate` subset orders them differently) may have
// left one in a task's box.
beforeAll(() => {
  localStorage.removeItem("ovra.task.drafts");
  resetTaskReplies();
});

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

const use = (id: string, name: string, input: Record<string, unknown>): AgentMessage => ({
  kind: "tool_use",
  id,
  name,
  input,
  call: claudeCall(name, input),
});

it("folds a burst of work into one line, says what runs now with Stop, and sends from the composer", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the export", { state: "working" });
  core.transcripts.set("s1", [
    { kind: "user_text", text: "Fix the export", from: "person" },
    use("r1", "Read", { file_path: "/demo/a.ts" }),
    { kind: "tool_result", tool_use_id: "r1", output: "ok", is_error: false },
    use("x1", "Bash", { command: "npm test" }),
    { kind: "tool_result", tool_use_id: "x1", output: "1 passed", is_error: false },
    { kind: "assistant_text", text: "Tests pass. Now the button." },
    use("r2", "Read", { file_path: "/demo/button.ts" }),
    { kind: "tool_result", tool_use_id: "r2", output: "ok", is_error: false },
    use("x2", "Bash", { command: "npm run build" }),
  ]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  await agentSessions(core).loadTranscript("s1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();

  const bursts = [...document.querySelectorAll<HTMLDetailsElement>("[data-testid=burst]")];
  expect(bursts[0]?.querySelector("summary")?.textContent).toBe("Ran 1 command, read 1 file");
  // A finished burst stays folded; the one the agent is in shows its steps as they happen.
  expect(bursts.map((b) => b.open)).toEqual([false, true]);
  // The live one shows its latest steps, the one running last.
  const live = bursts[1];
  expect(live?.querySelector("[data-testid=earlier-steps]")).toBeNull();
  expect([...(live?.querySelectorAll(":scope > .cards > .step summary") ?? [])].at(-1)?.textContent).toContain(
    "npm run build",
  );
  // What runs now is above the composer, not at the end of the transcript.
  expect(document.querySelector("[data-testid=live-activity]")).toBeNull();
  expect(document.querySelector("[data-testid=task-live] .what")?.textContent).toBe("Running: npm run build");
  document.querySelector<HTMLButtonElement>("[data-testid=task-live] button")?.click();
  await settle();
  expect(core.sent("agents.interrupt")).toHaveLength(1);

  const field = document.querySelector<HTMLTextAreaElement>("#task-message");
  // `!` runs a command while the agent works too, so the field says so then as well.
  expect(field?.placeholder).toBe("Type / for commands or ! for the shell");
  const send = document.querySelector<HTMLButtonElement>("[data-testid=task-composer] button[type=submit]");
  expect([send?.disabled, send?.getAttribute("aria-label")]).toEqual([true, "Send after this step"]);
  if (field) {
    field.value = "also the docs";
    field.dispatchEvent(new Event("input"));
  }
  flushSync();
  field?.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", key: "Enter", bubbles: true }));
  await settle();
  expect(core.sent("agents.queue").map((c) => c.params.text)).toEqual(["also the docs"]);
  expect(document.querySelector("[data-testid=queued-message] .text")?.textContent).toBe("also the docs");
  expect(field?.value).toBe("");
});

it("shows the agent's screenshot from its own session, fetched once", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Check the page", { state: "idle" });
  core.transcripts.set("s1", [
    { kind: "user_text", text: "Check the page", from: "person" },
    use("b1", "mcp__ovra__browser_screenshot", { page_id: "pg1" }),
    { kind: "tool_result", tool_use_id: "b1", output: '{"shot":4}\n[image]', is_error: false },
    { kind: "assistant_text", text: "Looks right." },
  ]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  await agentSessions(core).loadTranscript("s1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();
  await settle();
  expect(core.sent("browser.shot").map((c) => c.params)).toEqual([{ session: "s1", id: 4 }]);
  expect(document.querySelector("[data-testid=step-shot]")?.getAttribute("src")).toBe("data:image/png;base64,AA==");
});

it("says Thinking in the conversation until the turn shows something, and once", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the export", { state: "working" });
  core.transcripts.set("s1", [{ kind: "user_text", text: "Fix the export", from: "person" }]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  await agentSessions(core).loadTranscript("s1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();
  const thinking = () => document.querySelector("[data-testid=transcript] [data-testid=task-thinking]");
  expect(thinking()?.textContent?.replace(/\s+/g, " ").trim()).toBe("Thinking");
  // Said once: the line above the reply box waits for a step.
  expect(document.querySelector("[data-testid=task-live]")).toBeNull();
  core.emit({ type: "agents.text_delta", data: { session: "s1", text: "The export", seq: 1 } });
  await settle();
  expect(thinking()).toBeNull();
  expect(document.querySelector("[data-testid=streaming-text]")).not.toBeNull();
});

it("a reply that comes while the window is behind another app waits under a New line until the person is back", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the export", { state: "working" });
  core.transcripts.set("s1", [{ kind: "user_text", text: "Fix the export", from: "person" }]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  await agentSessions(core).loadTranscript("s1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();
  window.dispatchEvent(new Event("blur"));
  core.message("s1", { kind: "assistant_text", text: "Fixed: the export keeps the header now." });
  core.message("s1", { kind: "turn_end", usage: { input_tokens: 0, output_tokens: 0 } } as AgentMessage);
  await settle();
  expect(document.querySelector("[data-testid=new-divider]")).toBeNull();
  window.dispatchEvent(new Event("focus"));
  await settle();
  const divider = document.querySelector("[data-testid=new-divider]");
  expect(divider?.nextElementSibling?.textContent).toContain("Fixed: the export keeps the header now.");
});

it("opened from a report the Coordinator retold, shows the lead's report at the top, once", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Redmine for me", { state: "idle" });
  core.transcripts.set("s1", [
    { kind: "user_text", text: "Which issues are mine?", from: "person" },
    { kind: "assistant_text", text: "Three issues are yours.", at_ms: 20 },
    { kind: "user_text", text: "And later?", from: "person" },
    { kind: "assistant_text", text: "Later words.", at_ms: 90 },
  ]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  workspace.openTask("s1", 30);
  await agentSessions(core).show("p1");
  await agentSessions(core).loadTranscript("s1");
  const seen: string[] = [];
  const scroll = Element.prototype.scrollIntoView;
  Element.prototype.scrollIntoView = function (this: Element) {
    seen.push(this.textContent ?? "");
  };
  try {
    app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
    await settle();
    await settle();
  } finally {
    Element.prototype.scrollIntoView = scroll;
  }
  expect(seen).toHaveLength(1);
  expect(seen[0]).toContain("Three issues are yours.");
  expect(workspace.openAt).toBeNull();
});
