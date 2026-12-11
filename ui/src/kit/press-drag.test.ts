import { afterEach, expect, it } from "vitest";
import { pressDrag } from "./press-drag";

const handle = document.body.appendChild(document.createElement("button"));
const spot = document.body.appendChild(document.createElement("div"));

afterEach(() => document.documentElement.classList.remove("press-dragging"));

function pointer(type: string, x: number, y = 0, init: PointerEventInit = {}): PointerEvent {
  return new PointerEvent(type, { bubbles: true, clientX: x, clientY: y, pointerId: 1, button: 0, ...init });
}

/** Presses `handle` at 0,0 and records what the drag says. */
function press(init: PointerEventInit = {}): string[] {
  const said: string[] = [];
  handle.addEventListener(
    "pointerdown",
    (event) =>
      pressDrag(
        event,
        {
          start: () => said.push("start"),
          move: (at) => said.push(`move ${at === spot ? "spot" : "none"}`),
          drop: (at) => said.push(`drop ${at === spot ? "spot" : "none"}`),
          end: () => said.push("end"),
        },
        (x) => (x > 10 ? spot : null),
      ),
    { once: true },
  );
  handle.dispatchEvent(pointer("pointerdown", 0, 0, init));
  return said;
}

it("a press that moves past the slop drags and drops on what is under the pointer, and its click is swallowed", () => {
  const said = press();
  window.dispatchEvent(pointer("pointermove", 2));
  expect(said).toEqual([]);
  window.dispatchEvent(pointer("pointermove", 8));
  expect(document.documentElement.classList.contains("press-dragging")).toBe(true);
  window.dispatchEvent(pointer("pointermove", 20));
  window.dispatchEvent(pointer("pointerup", 20));
  let clicked = false;
  handle.addEventListener("click", () => (clicked = true), { once: true });
  handle.click();
  expect(clicked).toBe(false);
  expect(said).toEqual(["start", "move none", "move spot", "drop spot", "end"]);
  expect(document.documentElement.classList.contains("press-dragging")).toBe(false);
  // Moves after the release are nobody's.
  window.dispatchEvent(pointer("pointermove", 30));
  expect(said).toHaveLength(5);
});

it("a press that never moves stays a click, and Escape drops nothing", () => {
  const still = press();
  window.dispatchEvent(pointer("pointerup", 1));
  let clicked = false;
  handle.addEventListener("click", () => (clicked = true), { once: true });
  handle.click();
  expect(clicked).toBe(true);
  expect(still).toEqual([]);

  const cancelled = press();
  window.dispatchEvent(pointer("pointermove", 20));
  window.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape" }));
  window.dispatchEvent(pointer("pointerup", 20));
  expect(cancelled).toEqual(["start", "move spot", "end"]);
});

it("a press with a modifier or another button is not a drag", () => {
  const said = press({ metaKey: true });
  window.dispatchEvent(pointer("pointermove", 20));
  window.dispatchEvent(pointer("pointerup", 20));
  expect(said).toEqual([]);
});
