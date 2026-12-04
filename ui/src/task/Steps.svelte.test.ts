import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { Step } from "../lib/protocol";
import Steps from "./Steps.svelte";

let app: Record<string, unknown> | null = null;
const target = document.body.appendChild(document.createElement("div"));

afterEach(() => {
  if (app) unmount(app);
  app = null;
});

const plan: Step[] = [
  { text: "Check the sign-in on the server", state: "done" },
  { text: "Fix the button", state: "now" },
  { text: "Test it all", state: "next" },
];

it("lists the plan with a check, the turning ring and a dashed ring", () => {
  app = mount(Steps, { target, props: { steps: plan, working: true } });
  flushSync();
  const rows = [...target.querySelectorAll("li")];
  expect(rows.map((li) => li.textContent?.trim())).toEqual([
    "Check the sign-in on the server, done",
    "Fix the button, now",
    "Test it all, next",
  ]);
  const glyphs = rows.map((li) => li.querySelector(".glyph"));
  expect(glyphs[0]?.classList.contains("done")).toBe(true);
  expect(glyphs[1]?.classList.contains("working")).toBe(true);
  expect(glyphs[1]?.classList.contains("still")).toBe(false);
  expect(glyphs[2]?.classList.contains("still")).toBe(true);
});

it("stills the step at hand while the task does not work", () => {
  app = mount(Steps, { target, props: { steps: plan, working: false } });
  flushSync();
  expect(target.querySelectorAll(".glyph.still")).toHaveLength(2);
});

it("reads every step as done once the task's work is kept or discarded", () => {
  app = mount(Steps, { target, props: { steps: plan, working: false, over: true } });
  flushSync();
  expect([...target.querySelectorAll("li")].map((li) => li.dataset.state)).toEqual(["done", "done", "done"]);
});
