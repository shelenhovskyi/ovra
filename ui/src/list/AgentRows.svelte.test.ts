import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import AgentRows from "./AgentRows.svelte";
import { agentFold } from "./agent-fold.svelte";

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

function show(props: { all: boolean; beside?: string | null; selected?: string }) {
  const opened: string[] = [];
  if (!props.all && !agentFold.isFolded("t1")) agentFold.toggle("t1");
  app = mount(AgentRows, {
    target,
    props: {
      task: "t1",
      parts,
      waits: (id: string) => id === "b",
      selected: props.selected ?? "t1",
      beside: props.beside ?? null,
      onopen: (id: string) => opened.push(id),
    },
  });
  flushSync();
  const rows = () => [...target.querySelectorAll<HTMLButtonElement>("[data-testid=agent-row]")];
  return { opened, rows };
}

it("hangs every agent of a task under it, the waiting one first, with no state words in sight", () => {
  const { rows, opened } = show({ all: true });
  expect(rows().map((r) => r.dataset.row)).toEqual(["b", "a"]);
  // The glyph says the state; the word is only for screen readers and the tooltip.
  expect(rows()[0]?.querySelector(".visually-hidden")?.textContent).toBe(", Ready for review");
  expect(rows()[0]?.title).toBe("Play a melody · Ready for review");
  const fold = target.querySelector<HTMLButtonElement>("[aria-expanded]");
  expect(fold?.textContent).toBe("1 done");
  fold?.click();
  flushSync();
  expect(rows().map((r) => r.dataset.row)).toEqual(["b", "a", "c"]);
  rows()[1]?.click();
  expect(opened).toEqual(["a"]);
});

it("shows only the agent that waits, and the one open, under a task the person folded", () => {
  const { rows } = show({ all: false });
  expect(rows().map((r) => r.dataset.row)).toEqual(["b"]);
  expect(target.querySelector("[aria-expanded]")).toBeNull();
  unmount(app as Record<string, unknown>);
  app = null;
  const again = show({ all: false, selected: "a" });
  expect(again.rows().map((r) => r.dataset.row)).toEqual(["b", "a"]);
});

it("keeps the task's fold and its open done agents when drawn again, as after a switch of project", () => {
  show({ all: true }).rows();
  target.querySelector<HTMLButtonElement>("[aria-expanded]")?.click();
  flushSync();
  unmount(app as Record<string, unknown>);
  app = null;
  const { rows } = show({ all: true });
  expect(rows().map((r) => r.dataset.row)).toEqual(["b", "a", "c"]);
  expect(JSON.parse(localStorage.getItem("ovra.list.agents_done_open") ?? "[]")).toEqual(["t1"]);
});

it("outlines the agent open beside its task, and fills the one in the centre", () => {
  const { rows } = show({ all: true, beside: "b" });
  expect(rows()[0]?.classList.contains("beside")).toBe(true);
  expect(rows()[0]?.getAttribute("aria-current")).toBeNull();
  unmount(app as Record<string, unknown>);
  app = null;
  const again = show({ all: true, selected: "a" });
  expect(again.rows()[1]?.getAttribute("aria-current")).toBe("page");
});
