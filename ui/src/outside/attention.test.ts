import { expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import type { SessionRole } from "../agents/sessions.svelte";
import { claudeCall } from "../approvals/claude-calls";
import type { ReviewItem, SessionId } from "../lib/protocol";
import type { Need } from "../needs/queue";
import { attentionOf, questionOf } from "./attention";
import { pressedKeys } from "./keys";
import { OutsidePrefs } from "./prefs.svelte";

const core = new FakeAgentCore();
const fix = core.addSession("p1", "Fix login", { state: "failed", message: "exit 1" });
const sort = core.addSession("p1", "  ", { state: "working" });
const queued = core.addSession("p1", "Later", { state: "queued" });
const gone = core.addSession("p1", "Closed one", { state: "working" });

const failed = (lead: SessionId): Need => ({
  what: "failed",
  message: "exit 1",
  key: `failed:${lead}`,
  kind: "failed",
  lead,
  session: lead,
  task: null,
  since: null,
});

const review = (session: SessionId): Need => ({
  what: "review",
  review: { files: [{ path: "a.ts", by: "agent" }] } as unknown as ReviewItem,
  key: `review:${session}`,
  kind: "review",
  lead: session,
  session,
  task: null,
  since: null,
});

it("lists one row per task: what waits in the Needs you order, then the tasks at work and for how long", () => {
  const lead = core.addSession("p2", "Split task", { state: "working" });
  const part = core.addSession("p2", "Part one", { state: "working" });
  lead.status_since_ms = 50_000;
  part.status_since_ms = 40_000;
  const roles = new Map<SessionId, SessionRole>([
    [lead.id, { kind: "coordinator", task: "t1" }],
    [part.id, { kind: "worker", task: "t1", name: "one", branch: "b", worktree: "/w" } as SessionRole],
  ]);
  sort.status_since_ms = 1_000;
  lead.kind = "bug";
  const attention = attentionOf(
    {
      needs: [failed(fix.id), { ...failed(fix.id), key: "failed:again" }, review(sort.id)],
      sessions: [fix, sort, queued, gone, lead, part],
      hidden: new Set([gone.id]),
      roles,
      projectName: (id) => (id === "p2" ? "spark" : ""),
      warning: () => "",
      now: 13 * 60_000 + 40_000,
      projects: [{ id: "p2", name: "spark" }],
      current: "p2",
    },
    { icon: true, badge: false, dark: true },
  );
  const none = { ask: null, kind: null, question: null };
  expect(attention).toEqual({
    icon: true,
    badge: false,
    dark: true,
    tasks: [
      { ...none, key: `failed:${fix.id}`, project: "", title: "Fix login", line: "2 failed steps", state: "needs" },
      {
        ...none,
        key: `review:${sort.id}`,
        project: "",
        title: "Untitled task",
        line: "1 changed file",
        state: "review",
      },
      // Queued has not begun, the closed one is hidden, and a part at work is its task's, since the first began.
      {
        ...none,
        key: `working:${lead.id}`,
        project: "spark",
        title: "Split task",
        line: "13 min",
        state: "working",
        kind: "bug",
      },
    ],
    projects: [{ id: "p2", name: "spark" }],
    current: "p2",
  });
});

it("records the physical keys, whatever the layout", () => {
  const press = (code: string, mods: Partial<KeyboardEvent> = {}) => ({
    code,
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    ...mods,
  });
  expect(pressedKeys(press("Space", { altKey: true }), true)).toBe("Alt+Space");
  // A Ukrainian layout types a Cyrillic letter on KeyK: the key is still K.
  expect(pressedKeys(press("KeyK", { metaKey: true, shiftKey: true }), true)).toBe("Mod+Shift+K");
  expect(pressedKeys(press("KeyK", { ctrlKey: true, altKey: true }), true)).toBe("Ctrl+Alt+K");
  expect(pressedKeys(press("KeyK", { ctrlKey: true, altKey: true }), false)).toBe("Mod+Alt+K");
  expect(pressedKeys(press("F5", { altKey: true }), false)).toBe("Alt+F5");
  expect(pressedKeys(press("Digit1", { altKey: true }), false)).toBe("Alt+1");
  // Only modifiers so far, no modifier, the Windows key, keys a shortcut cannot use.
  expect(pressedKeys(press("AltLeft", { altKey: true }), true)).toBeNull();
  expect(pressedKeys(press("KeyK"), true)).toBeNull();
  expect(pressedKeys(press("KeyK", { metaKey: true, altKey: true }), false)).toBeNull();
  expect(pressedKeys(press("Enter", { altKey: true }), true)).toBeNull();
  expect(pressedKeys(press("F13", { altKey: true }), true)).toBeNull();
});

it("keeps the menu-bar icon and the badge on and the shortcut off until the person chooses", () => {
  const kept = new Map<string, string>();
  const storage = { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => kept.set(k, v) };
  const prefs = new OutsidePrefs(storage);
  expect([prefs.icon, prefs.badge, prefs.shortcut]).toEqual([true, true, null]);
  // Off as it was the old default, not the person's choice: on.
  expect(new OutsidePrefs({ getItem: () => '{"icon":false}', setItem: () => {} }).icon).toBe(true);
  prefs.icon = false;
  prefs.badge = false;
  prefs.shortcutError = "Another app uses Alt+Space.";
  prefs.shortcut = "Alt+Space";
  expect(prefs.shortcutError).toBeNull();
  const again = new OutsidePrefs(storage);
  expect([again.icon, again.badge, again.shortcut]).toEqual([false, false, "Alt+Space"]);
  expect(new OutsidePrefs({ getItem: () => "{", setItem: () => {} }).badge).toBe(true);
});

it("offers no answer for a request with a warning beside Allow, and spells out only what the row does not say", () => {
  const ask = core.addSession("p1", "Fix login", { state: "waiting_for_approval" });
  const tool = (id: string, command: string): Need => ({
    what: "tool",
    request: {
      id,
      session: ask.id,
      project: "p1",
      tool: "Bash",
      input: { command },
      title: null,
      call: claudeCall("Bash", { command }),
    },
    key: `tool:${id}`,
    kind: "approval",
    lead: ask.id,
    session: ask.id,
    task: null,
    since: null,
  });
  const of = (need: Need, warning: string) =>
    attentionOf(
      {
        needs: [need],
        sessions: [ask],
        hidden: new Set(),
        roles: new Map(),
        projectName: () => "",
        warning: () => warning,
        now: 0,
      },
      { icon: true, badge: true, dark: false },
    ).tasks[0];
  expect(of(tool("q1", "npm test"), "")).toMatchObject({ line: "Run npm test", ask: "npm test" });
  expect(of(tool("q2", "npm test"), "No sandbox")).toMatchObject({ line: "Wants to run a command", ask: null });
  expect(of(tool("q3", "npm test"), "Runs outside the project")?.ask).toBeNull();
});

it("hands the panel a question it answers with one press: options, or Done with its fallback", () => {
  const entry = (body: Record<string, unknown>) =>
    ({
      what: "question",
      entry: {
        id: 4,
        author: { kind: "coordinator" },
        body: { kind: "question", to: "person", text: "Push?", ...body },
      },
      key: "question:t1:4",
      kind: "question",
      lead: fix.id,
      session: fix.id,
      task: "t1",
      since: null,
    }) as unknown as Need;
  expect(questionOf(entry({ options: ["Push", "Later"], recommended: 1 }))).toEqual({
    text: "Push?",
    options: ["Push", "Later"],
    recommended: 1,
  });
  expect(questionOf(entry({ done: "Signed in", fallback: "I can't" }))).toEqual({
    text: "Push?",
    options: ["I can't", "Signed in"],
    recommended: 1,
  });
  // Words to write, or settings to look over: in the window.
  expect(questionOf(entry({}))).toBeNull();
  expect(questionOf(entry({ options: ["Yes"], settings: [{}] }))).toBeNull();
  expect(questionOf(failed(fix.id))).toBeNull();
});
