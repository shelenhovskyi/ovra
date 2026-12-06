import { expect, it } from "vitest";
import { CommandHistory } from "./command-history";

const press = (code: string, extra: KeyboardEventInit = {}) => new KeyboardEvent("keydown", { code, ...extra });

it("goes back through earlier commands, newest first, and forward to the draft", () => {
  const history = new CommandHistory(() => ["ls", "git status", "pnpm test"]);
  expect(history.key(press("ArrowUp"), "!pn")).toBe("!pnpm test");
  expect(history.key(press("ArrowUp"), "!pnpm test")).toBe("!git status");
  expect(history.key(press("ArrowUp"), "!git status")).toBe("!ls");
  // Nothing older: the press is the field's own.
  expect(history.key(press("ArrowUp"), "!ls")).toBeNull();
  expect(history.key(press("ArrowDown"), "!ls")).toBe("!git status");
  expect(history.key(press("ArrowDown"), "!git status")).toBe("!pnpm test");
  expect(history.key(press("ArrowDown"), "!pnpm test")).toBe("!pn");
  expect(history.key(press("ArrowDown"), "!pn")).toBeNull();
});

it("leaves multi-line text, modified keys and other keys to the field", () => {
  const history = new CommandHistory(() => ["ls"]);
  expect(history.key(press("ArrowUp"), "!echo a\necho b")).toBeNull();
  expect(history.key(press("ArrowUp", { shiftKey: true }), "!")).toBeNull();
  expect(history.key(press("KeyK"), "!")).toBeNull();
});

it("starts from the newest again after a run", () => {
  const history = new CommandHistory(() => ["ls", "pwd"]);
  history.key(press("ArrowUp"), "!");
  history.key(press("ArrowUp"), "!pwd");
  history.reset();
  expect(history.key(press("ArrowUp"), "!")).toBe("!pwd");
});
