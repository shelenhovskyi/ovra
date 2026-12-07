import { afterEach, expect, it, vi } from "vitest";
import { takeLostFocus } from "./focus-lost";

afterEach(() => {
  vi.useRealTimers();
  document.body.replaceChildren();
});

it("takes focus that a view change left on the body, and leaves focus the person put elsewhere", () => {
  vi.useFakeTimers();
  const heading = document.body.appendChild(document.createElement("h3"));
  heading.tabIndex = -1;
  takeLostFocus(heading);
  vi.runAllTimers();
  expect(document.activeElement).toBe(heading);

  const field = document.body.appendChild(document.createElement("input"));
  field.focus();
  const other = document.body.appendChild(document.createElement("button"));
  takeLostFocus(other);
  vi.runAllTimers();
  expect(document.activeElement).toBe(field);
});
