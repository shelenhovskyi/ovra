import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { Card } from "../home/cards";
import Row from "./Row.svelte";

let app: Record<string, unknown> | null = null;
const target = document.body.appendChild(document.createElement("div"));

afterEach(() => {
  if (app) unmount(app);
  app = null;
});

function card(word: Card["word"], since: number | null): Card {
  return {
    id: "s1",
    title: "Fix it",
    word,
    needs: null,
    line: "",
    since,
    parts: [],
    repos: [],
    column: "finished",
    follows: null,
    after: null,
  };
}

function show(props: { card: Card; selected?: string }) {
  const state = $state(props);
  app = mount(Row, {
    target,
    props: {
      get card() {
        return state.card;
      },
      get selected() {
        return state.selected ?? "coordinator";
      },
      now: Date.now(),
      stop: null,
      onopen: () => {},
    },
  });
  flushSync();
  return state;
}

const glyph = () => target.querySelector(".glyph");

it("pops the glyph of a task that just became ready, not of one that was ready long ago", () => {
  show({ card: card("ready-for-review", Date.now()) });
  expect(glyph()?.classList.contains("enter")).toBe(true);
  unmount(app as Record<string, unknown>);
  app = null;
  const shown = show({ card: card("working", Date.now() - 60_000) });
  expect(glyph()?.classList.contains("enter")).toBe(false);
  // It works, then is ready a moment ago: the glyph pops while the row stays.
  shown.card = card("ready-for-review", Date.now());
  flushSync();
  expect(glyph()?.classList.contains("enter")).toBe(true);
  // Ready long ago, as the window's loading tells it: still.
  shown.card = card("working", Date.now());
  flushSync();
  shown.card = card("ready-for-review", Date.now() - 60 * 60_000);
  flushSync();
  expect(glyph()?.classList.contains("enter")).toBe(false);
});

it("draws no part rows of its own: parts hang under it in AgentRows", () => {
  const task: Card = {
    ...card("wants-approval", null),
    parts: [{ id: "p1", name: "docs", word: "wants-approval" }],
  };
  app = mount(Row, { target, props: { card: task, selected: "s1", now: Date.now(), stop: null, onopen: () => {} } });
  flushSync();
  expect(target.querySelectorAll("[data-row]")).toHaveLength(1);
});

it("keeps a task's word for screen readers and the tooltip, even open, and gives a question its own glyph", () => {
  const shown = show({ card: card("kept", null) });
  const state = () => target.querySelector(".row.task .state");
  const hidden = () => state()?.classList.contains("visually-hidden");
  expect(state()?.textContent).toBe("Kept");
  expect(hidden()).toBe(true);
  shown.card = card("ready-for-review", null);
  shown.selected = shown.card.id;
  flushSync();
  // The glyph says it: the title keeps the row's width (owner, 2026-12-06).
  expect(hidden()).toBe(true);
  expect(target.querySelector(".row.task [data-status]")?.getAttribute("data-status")).toBe("ready");
  expect(target.querySelector(".row.task")?.getAttribute("title")).toContain("Ready for review");
  shown.card = card("asks-you", null);
  flushSync();
  expect(state()?.textContent).toBe("Asks you");
  expect(hidden()).toBe(true);
  expect(target.querySelector(".row.task [data-status]")?.getAttribute("data-status")).toBe("asks");
});

it("draws how far the task's plan is in its ring, and says the count in words only", () => {
  const shown = show({ card: card("working", null) });
  expect(target.querySelector("[data-testid=row-steps]")).toBeNull();
  expect(target.querySelector("[data-progress]")).toBeNull();
  shown.card = { ...card("working", null), steps: "2/4" };
  flushSync();
  // No "2/4" beside the title (owner, 2026-12-08): the ring is as long as the share done.
  expect(target.querySelector(".row.task [data-status]")?.getAttribute("data-progress")).toBe("2/4");
  expect(target.querySelector("[data-testid=row-steps]")?.textContent).toBe(", 2 of 4 steps done");
  expect(target.querySelector(".row.task")?.getAttribute("title")).toContain("Working · 2 of 4 steps done");
  expect(target.querySelector(".row.task .check")).toBeNull();
  shown.card = { ...card("working", null), steps: "4/4" };
  flushSync();
  // Every step done, still working: the ring keeps a gap and a check stands inside.
  expect(target.querySelector(".row.task .check")).not.toBeNull();
  shown.card = { ...card("ready-for-review", null), steps: "4/4" };
  flushSync();
  expect(target.querySelector("[data-progress]")).toBeNull();
  expect(target.querySelector(".row.task [data-status]")?.getAttribute("data-status")).toBe("ready");
  shown.card = { ...card("working", null), steps: "1/3", kind: "bug" };
  flushSync();
  expect(target.querySelector(".row.task [data-kind] [data-progress]")?.getAttribute("data-progress")).toBe("1/3");
});

it("draws the task's kind in its state's colour, with a mark for the state, once it has one", () => {
  const shown = show({ card: card("working", null) });
  expect(target.querySelector(".row.task .glyph")).not.toBeNull();
  shown.card = { ...card("asks-you", null), kind: "bug" };
  flushSync();
  const icon = target.querySelector(".row.task [data-kind]");
  expect(target.querySelector(".row.task .glyph")).toBeNull();
  expect([icon?.getAttribute("data-kind"), icon?.getAttribute("data-status")]).toEqual(["bug", "asks"]);
  expect(icon?.querySelector(".mark")).not.toBeNull();
  expect(target.querySelector(".row.task")?.getAttribute("title")).toBe("Fix it · Bug · Asks you");
  // Hovering the icon says what the kind means.
  expect(icon?.getAttribute("title")).toBe("Bug: fixes something broken");
  // Done: grey and no mark.
  shown.card = { ...card("kept", null), kind: "bug" };
  flushSync();
  expect(target.querySelector(".row.task [data-kind] .mark")).toBeNull();
});

it("puts a dot on a task with replies the person has not seen, and none on the open one", () => {
  const props = { card: card("stopped", null), selected: "coordinator", now: Date.now(), stop: null, onopen: () => {} };
  app = mount(Row, { target, props: { ...props, replies: 2 } });
  flushSync();
  expect(target.querySelector("[data-testid=row-new]")).not.toBeNull();
  expect(target.querySelector(".row.task")?.getAttribute("title")).toContain("2 new replies");
  unmount(app);
  app = mount(Row, { target, props: { ...props, selected: "s1", replies: 2 } });
  flushSync();
  expect(target.querySelector("[data-testid=row-new]")).toBeNull();
});

it("shows work to look at as an eye at the row's end: a press on it looks, the rest of the row opens the task", () => {
  const pressed: string[] = [];
  app = mount(Row, {
    target,
    props: {
      card: card("ready-for-review", null),
      selected: "coordinator",
      now: Date.now(),
      stop: null,
      look: "waits",
      onopen: (id: string) => pressed.push(`open ${id}`),
      onlook: (id: string) => pressed.push(`look ${id}`),
    },
  });
  flushSync();
  const eye = target.querySelector<HTMLElement>("[data-testid=row-eye]");
  expect(eye?.dataset.eye).toBe("waits");
  expect(target.querySelector("button")?.title).toContain("Ready to look at");
  eye?.click();
  target.querySelector<HTMLElement>(".title")?.click();
  expect(pressed).toEqual(["look s1", "open s1"]);
});

it("dims the eye of work kept on its own, and shows none without work to look at", () => {
  show({ card: card("kept", null) });
  expect(target.querySelector("[data-testid=row-eye]")).toBeNull();
  unmount(app as Record<string, unknown>);
  app = mount(Row, {
    target,
    props: { card: card("kept", null), selected: "coordinator", now: 0, stop: null, look: "kept", onopen: () => {} },
  });
  flushSync();
  expect(target.querySelector("[data-testid=row-eye]")?.classList.contains("kept")).toBe(true);
});

it("folds its agents by the chevron at its end or by Left and Right, and opens the task elsewhere", () => {
  let open = true;
  const opened: string[] = [];
  app = mount(Row, {
    target,
    props: {
      card: card("working", null),
      selected: "coordinator",
      now: Date.now(),
      stop: null,
      onopen: (id: string) => opened.push(id),
      get fold() {
        return { open, onfold: () => (open = !open) };
      },
    },
  });
  flushSync();
  const fold = target.querySelector<HTMLElement>("[data-fold]");
  expect(fold?.title).toBe("Fold agents");
  fold?.click();
  expect(open).toBe(false);
  const row = target.querySelector<HTMLElement>("[data-row]");
  row?.dispatchEvent(new KeyboardEvent("keydown", { code: "ArrowLeft", bubbles: true }));
  expect(open).toBe(false);
  row?.dispatchEvent(new KeyboardEvent("keydown", { code: "ArrowRight", bubbles: true }));
  expect(open).toBe(true);
  target.querySelector<HTMLElement>(".title")?.click();
  expect(opened).toEqual(["s1"]);
});
