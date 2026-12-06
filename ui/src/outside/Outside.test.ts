import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { sessionBrowsers } from "../browser/browser.svelte";
import type { Attention } from "../lib/transport";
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
  });
  return {
    core,
    sent,
    shortcuts,
    pick: (key: string) => pick?.(key),
    answer: (key: string, allow: boolean) => answer?.(key, allow),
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
