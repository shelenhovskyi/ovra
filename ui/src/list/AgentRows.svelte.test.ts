import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import AgentRows from "./AgentRows.svelte";
import { agentFold } from "./agent-fold.svelte";
import { FOLD_ALIKE_FROM } from "./branch";

let app: Record<string, unknown> | null = null;
const target = document.body.appendChild(document.createElement("div"));

afterEach(() => {
  if (app) unmount(app);
  app = null;
  agentFold.reset();
  localStorage.clear();
});

const parts = [
  { id: "a", name: "Docs", word: "working" as const },
  { id: "b", name: "Play a melody", word: "ready-for-review" as const },
  { id: "c", name: "Lint", word: "kept" as const },
];

function show(props: { all: boolean; selected?: string; parts?: typeof parts }) {
  const opened: string[] = [];
  if (!props.all && !agentFold.isFolded("t1")) agentFold.toggle("t1");
  app = mount(AgentRows, {
    target,
    props: {
      task: "t1",
      parts: props.parts ?? parts,
      waits: (id: string) => id === "b",
      selected: props.selected ?? "t1",
      onopen: (id: string) => opened.push(id),
    },
  });
  flushSync();
  const rows = () => [...target.querySelectorAll<HTMLButtonElement>("[data-testid=agent-row]")];
  return { opened, rows };
}

it("hangs every agent of a task under it, the waiting one first, with no state words in sight", () => {
  const { rows, opened } = show({ all: true });
  // The glyph says the state; the word is only for screen readers and the tooltip.
  expect(rows()[0]?.querySelector(".visually-hidden")?.textContent).toBe(", Ready for review");
  expect(rows()[0]?.title).toBe("Play a melody · Ready for review");
  // One finished agent: a small name with no glyph, no fold over it.
  expect(rows().map((r) => r.dataset.row)).toEqual(["b", "a", "c"]);
  expect(rows()[2]?.classList.contains("finished")).toBe(true);
  expect(rows()[2]?.querySelector("[data-status]")).toBeNull();
  expect(target.querySelector("[aria-expanded]")).toBeNull();
  rows()[1]?.click();
  expect(opened).toEqual(["a"]);
});

const many = [
  { id: "a", name: "Docs", word: "working" as const },
  ...["c1", "c2", "c3", "c4", "c5"].map((id) => ({ id, name: id, word: "kept" as const })),
];

it("shows the latest three finished agents and the rest behind +N more, kept open when drawn again", () => {
  const { rows } = show({ all: true, parts: many });
  expect(rows().map((r) => r.dataset.row)).toEqual(["a", "c3", "c4", "c5"]);
  const more = target.querySelector<HTMLButtonElement>("[aria-expanded]");
  expect(more?.textContent).toBe("+2 more");
  more?.click();
  flushSync();
  expect(rows().map((r) => r.dataset.row)).toEqual(["a", "c1", "c2", "c3", "c4", "c5"]);
  expect(more?.textContent).toBe("Show less");
  unmount(app as Record<string, unknown>);
  app = null;
  const again = show({ all: true, parts: many });
  expect(again.rows()).toHaveLength(6);
  expect(JSON.parse(localStorage.getItem("ovra.list.agents_done_open") ?? "[]")).toEqual(["t1"]);
});

it("shows only the agent open under a task the person folded, none when none is open", () => {
  show({ all: false });
  expect(target.querySelector("[data-testid=agent-branch]")).toBeNull();
  unmount(app as Record<string, unknown>);
  app = null;
  const again = show({ all: false, selected: "a" });
  expect(again.rows().map((r) => r.dataset.row)).toEqual(["a"]);
});

it("fills the agent open in the centre", () => {
  const { rows } = show({ all: true, selected: "a" });
  expect(rows()[1]?.getAttribute("aria-current")).toBe("page");
  expect(rows()[0]?.getAttribute("aria-current")).toBeNull();
});

it("names each agent on its own row when two work as their task does (owner, 2026-12-10)", () => {
  const team = [
    { id: "a", name: "Review today's commits", word: "working" as const },
    { id: "b", name: "Check the release notes", word: "working" as const },
  ];
  app = mount(AgentRows, {
    target,
    props: { task: "t1", parts: team, like: "working", waits: () => false, selected: "t1", onopen: () => {} },
  });
  flushSync();
  const rows = [...target.querySelectorAll<HTMLButtonElement>("[data-testid=agent-row]")];
  expect(rows.map((r) => r.querySelector(".name")?.textContent)).toEqual([
    "Review today's commits",
    "Check the release notes",
  ]);
  expect(target.querySelector("[data-testid=agents-alike]")).toBeNull();
});

it("draws a queued agent apart and says in its tooltip why it has not started", () => {
  const team = [
    { id: "a", name: "Docs", word: "working" as const },
    { id: "b", name: "Guest sign-in", word: "queued" as const, why: "It starts when a place for an agent frees up." },
  ];
  app = mount(AgentRows, {
    target,
    props: { task: "t1", parts: team, waits: () => false, selected: "t1", onopen: () => {} },
  });
  flushSync();
  const [working, queued] = [...target.querySelectorAll<HTMLButtonElement>("[data-testid=agent-row]")];
  expect(working?.parentElement?.classList.contains("queued")).toBe(false);
  expect(queued?.parentElement?.classList.contains("queued")).toBe(true);
  expect(queued?.title).toBe("Guest sign-in · Queued, not started yet. It starts when a place for an agent frees up.");
});

it("folds a very large team's agents in their task's own state into one quiet line that shows them on a press", () => {
  const team = [
    { id: "b", name: "Tests", word: "wants-approval" as const },
    ...Array.from({ length: FOLD_ALIKE_FROM }, (_, i) => ({
      id: `r${i}`,
      name: `Part ${i}`,
      word: "ready-for-review" as const,
    })),
  ];
  app = mount(AgentRows, {
    target,
    props: {
      task: "t1",
      parts: team,
      like: "ready-for-review",
      waits: () => true,
      selected: "t1",
      onopen: () => {},
    },
  });
  flushSync();
  const rows = () =>
    [...target.querySelectorAll<HTMLButtonElement>("[data-testid=agent-row]")].map((r) => r.dataset.row);
  const line = () => target.querySelector<HTMLButtonElement>("[data-testid=agents-alike]");
  expect(rows()).toEqual(["b"]);
  expect(line()?.textContent).toBe(`+${FOLD_ALIKE_FROM} agents ready for review`);
  line()?.click();
  flushSync();
  expect(rows()).toEqual(["b", ...team.slice(1).map((p) => p.id)]);
  expect([line()?.textContent, line()?.getAttribute("aria-expanded")]).toEqual(["Show less", "true"]);
});
