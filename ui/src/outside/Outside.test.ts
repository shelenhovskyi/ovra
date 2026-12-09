import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { sessionBrowsers } from "../browser/browser.svelte";
import type { Project } from "../lib/protocol";
import type { Attention } from "../lib/transport";
import { openProjects } from "../shell/open-projects.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { outsidePrefs } from "./prefs.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
let target: HTMLElement;

beforeEach(() => {
  outsidePrefs.icon = false;
  outsidePrefs.badge = true;
  outsidePrefs.shortcut = null;
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
});

/** The fake core as the desktop app's window sees it. */
function inApp() {
  const core = new FakeAgentCore();
  let pick: ((key: string) => void) | undefined;
  let answer: ((key: string, allow: boolean) => void) | undefined;
  let reply: ((key: string, text: string) => void) | undefined;
  let tell: ((project: string, text: string) => void) | undefined;
  const sent: Attention[] = [];
  const shortcuts: (string | null)[] = [];
  let refuse: string | null = null;
  Object.assign(core, {
    setAttention: async (attention: Attention) => void sent.push(attention),
    setGlobalShortcut: async (keys: string | null) => {
      shortcuts.push(keys);
      if (refuse) throw new Error(refuse);
    },
    onOpenNeed: (listener: (key: string) => void) => {
      pick = listener;
      return () => (pick = undefined);
    },
    onAnswerNeed: (listener: (key: string, allow: boolean) => void) => {
      answer = listener;
      return () => (answer = undefined);
    },
    onReplyNeed: (listener: (key: string, text: string) => void) => {
      reply = listener;
      return () => (reply = undefined);
    },
    onTell: (listener: (project: string, text: string) => void) => {
      tell = listener;
      return () => (tell = undefined);
    },
  });
  return {
    core,
    sent,
    shortcuts,
    pick: (key: string) => pick?.(key),
    answer: (key: string, allow: boolean) => answer?.(key, allow),
    reply: (key: string, text: string) => reply?.(key, text),
    tell: (project: string, text: string) => tell?.(project, text),
    refuse: (why: string | null) => (refuse = why),
  };
}

const field = (id: string) => target.querySelector<HTMLInputElement>(`[data-testid=${id}]`);
const button = (text: string) =>
  [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim().startsWith(text));

async function settle() {
  flushSync();
  await Promise.resolve();
  await Promise.resolve();
  flushSync();
}

it("shows no fields where there is no app, as in a browser tab", async () => {
  app = mount(TestHost, { target, props: { transport: new FakeAgentCore(), workspace: new Workspace() } });
  await settle();
  expect(target.textContent?.trim()).toBe("");
});

it("tells the app what waits and opens what the person picks in the icon's menu", async () => {
  const { core, sent, pick } = inApp();
  const waiting = core.addSession("p1", "Fix login", { state: "failed", message: "exit 1" });
  const busy = core.addSession("p1", "Sort imports", { state: "working" });
  const workspace = new Workspace();
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  void agentSessions(core).show("p1");
  await settle();
  expect(sent.at(-1)).toEqual({
    icon: false,
    badge: true,
    dark: expect.any(Boolean),
    projects: expect.any(Array),
    current: expect.any(String),
    tasks: [
      expect.objectContaining({ title: "Fix login", line: "Failed: Exit 1.", state: "needs", ask: null }),
      expect.objectContaining({ key: `working:${busy.id}`, title: "Sort imports", state: "working" }),
    ],
  });
  const count = sent.length;
  // The person turns the icon on: sent again; nothing changed: not sent.
  field("outside-icon")?.click();
  await settle();
  expect(sent.length).toBe(count + 1);
  expect(sent.at(-1)?.icon).toBe(true);
  await settle();
  expect(sent.length).toBe(count + 1);

  pick(sent.at(-1)?.tasks[0]?.key ?? "");
  await settle();
  expect(workspace.place.sheet).toMatchObject({ kind: "task", session: waiting.id });
  // A working task's row opens its conversation.
  pick(`working:${busy.id}`);
  await settle();
  expect(workspace.place.sheet).toMatchObject({ kind: "task", session: busy.id, tab: "conversation" });
});

it("answers a task's one approval picked in the icon's menu, and nothing it was not offered", async () => {
  const { core, sent, answer } = inApp();
  const one = core.addSession("p1", "Fix login", { state: "waiting_for_approval" });
  const two = core.addSession("p1", "Sort imports", { state: "waiting_for_approval" });
  core.ask({ id: "q1", session: one.id, project: "p1", tool: "Bash", input: { command: "npm test" }, title: null });
  core.ask({ id: "q2", session: two.id, project: "p1", tool: "Bash", input: { command: "ls" }, title: null });
  core.ask({ id: "q3", session: two.id, project: "p1", tool: "Bash", input: { command: "pwd" }, title: null });
  app = mount(TestHost, { target, props: { transport: core, workspace: new Workspace() } });
  void agentSessions(core).show("p1");
  await settle();
  expect(sent.at(-1)?.tasks).toEqual([
    expect.objectContaining({ key: "tool:q1", line: "Run npm test", ask: "npm test" }),
    expect.objectContaining({ key: "tool:q2", line: "2 approvals", ask: null }),
  ]);
  // Two wait in that task: the menu offers no answer, and one sent anyway is dropped.
  answer("tool:q2", true);
  answer("tool:q1", true);
  await settle();
  expect(core.sent("permissions.answer").map((c) => c.params)).toEqual([{ id: "q1", decision: "allow" }]);
  // Answered already, so no longer listed: a late pick sends nothing.
  answer("tool:q1", false);
  answer("tool:gone", true);
  await settle();
  expect(core.sent("permissions.answer")).toHaveLength(1);
  // A warning that comes after the menu was drawn takes its Allow back.
  core.ask({ id: "q4", session: one.id, project: "p1", tool: "Bash", input: { command: "ls" }, title: null });
  core.sandboxed(one.id, { name: "bwrap", network: "open", gaps: [] });
  await settle();
  answer("tool:q4", true);
  await settle();
  expect(core.sent("permissions.answer")).toHaveLength(1);
});

it("answers a site request picked in the icon's menu", async () => {
  const { core, answer } = inApp();
  const page = core.addSession("p1", "Check docs", { state: "working" });
  app = mount(TestHost, { target, props: { transport: core, workspace: new Workspace() } });
  void agentSessions(core).show("p1");
  sessionBrowsers(core).asks = [{ page: "pg", session: page.id, origin: "https://a.test" }];
  await settle();
  answer("site:pg:https://a.test", false);
  await settle();
  expect(core.sent("browser.answer_navigation").map((c) => c.params)).toEqual([
    { page: "pg", origin: "https://a.test", allow: false, script: undefined },
  ]);
});

it("sets the shortcut, says why the app refused one, records other keys and turns it off", async () => {
  const { core, shortcuts, refuse } = inApp();
  app = mount(TestHost, { target, props: { transport: core, workspace: new Workspace() } });
  await settle();
  expect(shortcuts).toEqual([null]);

  refuse("Another app uses these keys. Choose other keys.");
  button("Use")?.click();
  await settle();
  // Tried, refused, then back to none.
  expect(shortcuts.slice(-2)).toEqual(["Alt+Space", null]);
  expect(target.querySelector("[role=alert]")?.textContent).toBe("Another app uses these keys. Choose other keys.");
  // Back to the keys that work (none yet), so the next start does not try them again.
  expect(outsidePrefs.shortcut).toBeNull();
  expect(button("Use")).toBeDefined();

  refuse(null);
  button("Other keys")?.click();
  await settle();
  const recorder = field("outside-shortcut-record");
  expect(document.activeElement).toBe(recorder);
  recorder?.dispatchEvent(new KeyboardEvent("keydown", { code: "AltLeft", altKey: true, bubbles: true }));
  recorder?.dispatchEvent(
    new KeyboardEvent("keydown", { code: "KeyK", key: "\u043b", altKey: true, shiftKey: true, bubbles: true }),
  );
  await settle();
  expect(shortcuts.at(-1)).toBe("Alt+Shift+K");
  expect(target.querySelector("[role=alert]")).toBeNull();
  expect(document.activeElement).toBe(button("Change"));

  // Refused keys leave the working ones in place.
  refuse("Another app uses these keys. Choose other keys.");
  button("Change")?.click();
  await settle();
  field("outside-shortcut-record")?.dispatchEvent(
    new KeyboardEvent("keydown", { code: "Space", altKey: true, bubbles: true }),
  );
  await settle();
  expect(shortcuts.slice(-2)).toEqual(["Alt+Space", "Alt+Shift+K"]);
  expect(outsidePrefs.shortcut).toBe("Alt+Shift+K");
  expect(target.querySelector("[role=alert]")).not.toBeNull();
  refuse(null);

  button("Turn off")?.click();
  await settle();
  expect(shortcuts.at(-1)).toBeNull();
  expect(button("Use")).toBeDefined();
});

it("lets Esc leave the keys as they were", async () => {
  const { core, shortcuts } = inApp();
  app = mount(TestHost, { target, props: { transport: core, workspace: new Workspace() } });
  await settle();
  button("Other keys")?.click();
  await settle();
  field("outside-shortcut-record")?.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape", bubbles: true }));
  await settle();
  expect(shortcuts).toEqual([null]);
  expect(field("outside-shortcut-record")).toBeNull();
});

it("answers a question with an option picked in the panel, and tells an open project's Coordinator", async () => {
  const { core, sent, reply, tell } = inApp();
  const lead = core.addSession("p1", "Release notes", { state: "idle" });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: lead.id,
    workers: [],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  core.boards.set("t1", [
    {
      id: "b1",
      author: { kind: "coordinator" },
      body: { kind: "question", to: { kind: "person" }, text: "Ship today?", options: ["Yes", "No"], recommended: 0 },
    },
  ]);
  const projects = openProjects();
  const was = projects.list;
  projects.list = [{ id: "p1", name: "ovra" } as Project];
  try {
    app = mount(TestHost, { target, props: { transport: core, workspace: new Workspace() } });
    void agentSessions(core).show("p1");
    for (let i = 0; i < 4; i++) await settle();
    expect(sent.at(-1)?.tasks[0]).toMatchObject({
      key: "question:t1:b1",
      question: { text: "Ship today?", options: ["Yes", "No"], recommended: 0 },
    });
    expect(sent.at(-1)?.projects).toEqual([{ id: "p1", name: "ovra" }]);
    // Only an answer the question offers.
    reply("question:t1:b1", "Maybe");
    reply("question:t1:b1", "No");
    await settle();
    expect(core.sent("board.answer").map((c) => c.params)).toEqual([{ task: "t1", question: "b1", text: "No" }]);
    // Only an open project, and only words.
    tell("p9", "Add dark mode");
    tell("p1", "  ");
    tell("p1", "Add dark mode");
    await settle();
    expect(core.sent("coordinator.send").map((c) => c.params)).toEqual([{ project: "p1", text: "Add dark mode" }]);
  } finally {
    projects.list = was;
  }
});

it("opens a folder Ovra was opened with as a project, and a file in it", async () => {
  const core = new FakeAgentCore();
  const app2: Project = { id: "p2", name: "app", root: "/code/app", last_opened_ms: null, trusted: false };
  core.projects.push(app2);
  const added: string[] = [];
  const call = core.call.bind(core);
  core.call = (async (request) => {
    if (request.method !== "projects.add") return call(request);
    added.push(request.params.root);
    return { type: "projects.project", data: app2 };
  }) as typeof core.call;
  let send: ((targets: { folder: string; file: string | null }[]) => void) | undefined;
  Object.assign(core, {
    onOpenPaths: (listener: typeof send) => {
      send = listener;
      return () => (send = undefined);
    },
  });
  const workspace = new Workspace();
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  send?.([{ folder: "/code/app", file: "src/main.ts" }]);
  await vi.waitFor(() => expect(workspace.openPath).toBe("src/main.ts"));
  expect(added).toEqual(["/code/app"]);
  expect(workspace.project?.id).toBe("p2");
  expect(workspace.place.sheet).toMatchObject({ kind: "code" });
});

it("installs the ovra command, says when terminals will not find it, and removes it", async () => {
  const { core } = inApp();
  const calls: string[] = [];
  let state = { installed: false, on_path: false };
  Object.assign(core, {
    shellCommand: {
      status: async () => state,
      install: async () => {
        calls.push("install");
        state = { installed: true, on_path: false };
        return state;
      },
      remove: async () => {
        calls.push("remove");
        state = { installed: false, on_path: false };
        return state;
      },
    },
  });
  app = mount(TestHost, { target, props: { transport: core, workspace: new Workspace() } });
  await settle();
  const row = () => target.querySelector("[data-testid=command-line]");
  expect(row()?.textContent).not.toContain("PATH");
  button("Install")?.click();
  await settle();
  expect(calls).toEqual(["install"]);
  expect(row()?.textContent).toContain("~/.local/bin is not on your PATH");
  button("Remove")?.click();
  await settle();
  expect(calls).toEqual(["install", "remove"]);
  expect(button("Install")).toBeDefined();
});

it("shows no command line row where the app offers none", async () => {
  const { core } = inApp();
  Object.assign(core, { shellCommand: { status: async () => null } });
  app = mount(TestHost, { target, props: { transport: core, workspace: new Workspace() } });
  await settle();
  expect(target.querySelector("[data-testid=command-line]")).toBeNull();
});
