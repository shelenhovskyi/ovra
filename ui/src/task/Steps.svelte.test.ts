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

/** Opens the folded plan, as a press on its line does. */
function unfold(): HTMLButtonElement {
  const fold = target.querySelector<HTMLButtonElement>("[data-testid=task-steps-fold]");
  if (!fold) throw new Error("no fold");
  fold.click();
  flushSync();
  return fold;
}

it("folds the plan to the step at hand and how many are done, and opens it on a press", () => {
  app = mount(Steps, { target, props: { steps: plan, working: true } });
  flushSync();
  const fold = target.querySelector<HTMLButtonElement>("[data-testid=task-steps-fold]");
  expect(fold?.getAttribute("aria-expanded")).toBe("false");
  expect(fold?.textContent?.replace(/\s+/g, " ").trim()).toBe("Fix the button, now 1 of 3 , 1 of 3 done");
  expect(target.querySelector("ol")).toBeNull();
  unfold();
  expect(fold?.getAttribute("aria-expanded")).toBe("true");
  expect(target.querySelector("ol")?.id).toBe(fold?.getAttribute("aria-controls"));
  unfold();
  expect(target.querySelector("ol")).toBeNull();
});

it("folds a plan with nothing begun to its first step, and a finished one to one line", () => {
  const fresh: Step[] = plan.map((step) => ({ ...step, state: "next" }));
  app = mount(Steps, { target, props: { steps: fresh, working: false } });
  flushSync();
  expect(target.querySelector(".fold")?.textContent).toContain("Check the sign-in on the server");
  unmount(app);
  app = mount(Steps, { target, props: { steps: plan, working: false, over: true } });
  flushSync();
  expect(target.querySelector(".fold")?.textContent?.trim()).toBe("All 3 steps done");
  expect(target.querySelector(".fold .glyph.done")).not.toBeNull();
});

it("shows a plan of one step as it is, with nothing to fold", () => {
  app = mount(Steps, { target, props: { steps: plan.slice(1, 2), working: true } });
  flushSync();
  expect(target.querySelector(".fold")).toBeNull();
  expect(target.querySelectorAll("li")).toHaveLength(1);
});

it("lists the plan with a check, the turning ring on a lifted row and an empty circle", () => {
  app = mount(Steps, { target, props: { steps: plan, working: true } });
  flushSync();
  unfold();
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
  expect(glyphs[2]).toBeNull();
  expect(rows[2]?.querySelector(".todo")).not.toBeNull();
});

it("stills the step at hand while the task does not work", () => {
  app = mount(Steps, { target, props: { steps: plan, working: false } });
  flushSync();
  unfold();
  expect(target.querySelectorAll("li .glyph.still")).toHaveLength(1);
});

it("reads every step as done once the task's work is kept or discarded", () => {
  app = mount(Steps, { target, props: { steps: plan, working: false, over: true } });
  flushSync();
  unfold();
  expect([...target.querySelectorAll("li")].map((li) => li.dataset.state)).toEqual(["done", "done", "done"]);
});

it("leaves its line to the task's header: nothing shows until the header opens the list", () => {
  app = mount(Steps, { target, props: { steps: plan, working: false, line: false } });
  flushSync();
  expect(target.querySelector("[data-testid=task-steps]")).toBeNull();
  unmount(app);
  app = mount(Steps, { target, props: { steps: plan, working: false, line: false, open: true, listId: "plan" } });
  flushSync();
  expect(target.querySelector("[data-testid=task-steps-fold]")).toBeNull();
  expect(target.querySelector("ol")?.id).toBe("plan");
});
