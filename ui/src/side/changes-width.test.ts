import { afterEach, expect, it } from "vitest";
import { changesSide, changesWidth, keepChangesWidth } from "./changes-width";

afterEach(() => localStorage.clear());

it("opens a task's changes Full in a narrow or zoomed window and beside it otherwise, then as the person last chose", () => {
  expect(changesWidth(1099)).toBe("full");
  expect(changesWidth(1100)).toBe("side");
  expect(changesSide(800)).toEqual({ open: true, tab: "changes", scope: "task", width: "full" });
  // The pick is kept for windows of its kind only.
  keepChangesWidth("side", 800);
  expect(changesWidth(640)).toBe("side");
  expect(changesWidth(1440)).toBe("side");
  keepChangesWidth("full", 1440);
  expect(changesWidth(1920)).toBe("full");
  expect(changesWidth(640)).toBe("side");
  localStorage.setItem("ovra.changes-width", '{"narrow":"half"}');
  expect(changesWidth(640)).toBe("full");
  localStorage.setItem("ovra.changes-width", "{");
  expect(changesWidth(1440)).toBe("side");
});
