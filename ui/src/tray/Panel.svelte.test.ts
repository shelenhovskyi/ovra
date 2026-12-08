import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { ARM_MS } from "../approvals/queue.svelte";
import type { Attention, AttentionTask } from "../lib/transport";
import type { TrayBridge, TrayPick } from "./bridge";
import Panel from "./Panel.svelte";

let app: Record<string, unknown> | null = null;
let target: HTMLElement | null = null;

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
  if (app) unmount(app);
  app = null;
  target?.remove();
});

const task = (key: string, over: Partial<AttentionTask> = {}): AttentionTask => ({
  key,
  project: "",
  title: key,
  line: "",
  state: "needs",
  ask: null,
  kind: null,
  question: null,
  ...over,
});

const word = (tasks: AttentionTask[], projects = [{ id: "p1", name: "ovra" }]): Attention => ({
  icon: true,
  badge: true,
  dark: true,
  tasks,
  projects,
  current: "p1",
});

function open(first: Attention) {
  const picks: TrayPick[] = [];
  let listener: ((a: Attention) => void) | undefined;
  let shown: (() => void) | undefined;
  const bridge: TrayBridge = {
    onAttention: (l) => {
      listener = l;
      l(first);
    },
    onShown: (l) => {
      shown = l;
    },
    pick: async (p) => void picks.push(p),
  };
  target = document.createElement("div");
  document.body.append(target);
  app = mount(Panel, { target, props: { bridge } });
  flushSync();
  const el = target;
  return {
    picks: () => picks.filter((p) => p.pick !== "size"),
    wait: (ms = ARM_MS) => {
      vi.advanceTimersByTime(ms);
      flushSync();
    },
    show: () => {
      shown?.();
      flushSync();
    },
    say: (a: Attention) => {
      listener?.(a);
      flushSync();
    },
    text: (sel: string) => [...el.querySelectorAll(sel)].map((n) => n.textContent?.replace(/\s+/g, " ").trim()),
    press: (label: string) => {
      [...el.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === label)?.click();
      flushSync();
    },
    el,
  };
}

it("answers what waits right in the panel and opens the rest in the window", () => {
  const p = open(
    word([
      task("tool:1", { title: "Fix login", ask: "npm test", kind: "bug" }),
      task("question:t:1", {
        title: "Release",
        question: { text: "Ship today?", options: ["Yes", "No"], recommended: 0 },
      }),
      task("failed:s", { title: "Docs", line: "Failed: exit 1" }),
      task("working:a", { project: "spark", title: "Dark mode", line: "21 min", state: "working", kind: "feature" }),
      task("review:3", {
        project: "spark",
        title: "Sort imports",
        line: "Kept",
        state: "review",
        kind: "nope" as never,
      }),
    ]),
  );
  expect(p.text("h2")).toEqual(["Needs you · 3", "spark"]);
  expect(p.text("[data-testid=tray-need] .title")).toEqual(["Fix login", "Release", "Docs"]);
  expect(p.text("[data-testid=tray-need] .sub")).toEqual(["Failed: exit 1"]);
  expect(p.text("[data-testid=tray-row]")).toEqual(["Dark mode 21 min", "Sort imports Kept"]);
  // A press the moment the cards appear does nothing; a moment later it answers.
  p.press("Allow");
  expect(p.picks()).toEqual([]);
  p.wait();
  // Opened again under the icon: the answers wait again.
  p.show();
  p.press("Allow");
  expect(p.picks()).toEqual([]);
  p.wait();
  p.press("Allow");
  expect(p.picks()).toEqual([{ pick: "answer", key: "tool:1", allow: true }]);
  // Answered: "Sent" until the window's next word.
  expect(p.text(".sent")).toEqual(["Sent"]);
  // What waits changed (the card above left): the cards that moved wait a moment again.
  p.say(
    word([
      task("question:t:1", {
        title: "Release",
        question: { text: "Ship today?", options: ["Yes", "No"], recommended: 0 },
      }),
    ]),
  );
  p.press("No");
  expect(p.picks()).toHaveLength(1);
  p.wait();
  p.press("No");
  p.say(
    word([
      task("question:t:1", {
        title: "Release",
        question: { text: "Ship today?", options: ["Yes", "No"], recommended: 0 },
      }),
      task("working:a", { project: "spark", title: "Dark mode", line: "21 min", state: "working", kind: "feature" }),
    ]),
  );
  expect(p.text(".sent")).toEqual(["Sent"]);
  p.press("Dark mode 21 min");
  expect(p.picks().slice(1)).toEqual([
    { pick: "reply", key: "question:t:1", text: "No" },
    { pick: "need", key: "working:a" },
  ]);
  p.say(word([]));
  expect(p.text(".nothing")).toEqual(["Nothing going on"]);
  expect(p.text("h2")).toEqual([]);
});

it("tells the Coordinator of the window's project, or the one picked, with Enter", () => {
  const p = open(
    word(
      [],
      [
        { id: "p1", name: "ovra" },
        { id: "p2", name: "spark" },
      ],
    ),
  );
  const field = p.el.querySelector<HTMLTextAreaElement>("[data-testid=tray-tell]");
  const enter = () => {
    field?.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", bubbles: true, cancelable: true }));
    flushSync();
  };
  enter();
  expect(p.picks()).toEqual([]);
  if (field) field.value = "Add dark mode";
  field?.dispatchEvent(new Event("input", { bubbles: true }));
  enter();
  const select = p.el.querySelector<HTMLSelectElement>("select");
  if (select) select.value = "p2";
  select?.dispatchEvent(new Event("change", { bubbles: true }));
  if (field) field.value = "Fix the build";
  field?.dispatchEvent(new Event("input", { bubbles: true }));
  enter();
  expect(p.picks()).toEqual([
    { pick: "tell", project: "p1", text: "Add dark mode" },
    { pick: "tell", project: "p2", text: "Fix the build" },
  ]);
  expect(field?.value).toBe("");
  // Escape hides the panel.
  window.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape" }));
  flushSync();
  expect(p.picks().at(-1)).toEqual({ pick: "close" });
});

it("opens the window, Settings, and quits from More", () => {
  const p = open(word([]));
  p.press("Open Ovra");
  p.el.querySelector<HTMLButtonElement>("[aria-label=Settings]")?.click();
  p.el.querySelector<HTMLButtonElement>("[aria-label=More]")?.click();
  flushSync();
  window.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape" }));
  flushSync();
  expect(p.el.querySelector("[role=menu]")).toBeNull();
  p.el.querySelector<HTMLButtonElement>("[aria-label=More]")?.click();
  flushSync();
  p.press("Quit Ovra");
  expect(p.picks()).toEqual([{ pick: "open" }, { pick: "settings" }, { pick: "quit" }]);
});
