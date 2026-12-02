import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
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
  });
  return { core, sent, shortcuts, pick: (key: string) => pick?.(key), refuse: (why: string | null) => (refuse = why) };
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
  core.addSession("p1", "Sort imports", { state: "working" });
  const workspace = new Workspace();
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  void agentSessions(core).show("p1");
  await settle();
  expect(sent.at(-1)).toEqual({
    icon: false,
    badge: true,
    working: 1,
    needs: [{ key: expect.any(String), title: "Fix login · Failed: exit 1" }],
  });
  const count = sent.length;
  // The person turns the icon on: sent again; nothing changed: not sent.
  field("outside-icon")?.click();
  await settle();
  expect(sent.length).toBe(count + 1);
  expect(sent.at(-1)?.icon).toBe(true);
  await settle();
  expect(sent.length).toBe(count + 1);

  pick(sent.at(-1)?.needs[0]?.key ?? "");
  await settle();
  expect(workspace.place.sheet).toMatchObject({ kind: "task", session: waiting.id });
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
