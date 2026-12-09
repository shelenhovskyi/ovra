import { expect, it } from "vitest";
import type { AgentMessage } from "../lib/protocol";
import { MessageHistory, personMessages } from "./message-history";

const press = (code: string, extra: KeyboardEventInit = {}) => new KeyboardEvent("keydown", { code, ...extra });
/** A press with the caret at the end of `text`. */
const key = (history: MessageHistory, code: string, text: string, sent: string[], extra: KeyboardEventInit = {}) =>
  history.key(press(code, extra), text, text.length, text.length, sent);

const SENT = ["fix the login", "add a test", "ship it"];

it("goes back from an empty box, newest first, and forward to the empty box", () => {
  const history = new MessageHistory();
  expect(key(history, "ArrowDown", "", SENT)).toBeNull();
  expect(key(history, "ArrowUp", "", SENT)).toBe("ship it");
  expect(key(history, "ArrowUp", "ship it", SENT)).toBe("add a test");
  expect(key(history, "ArrowUp", "add a test", SENT)).toBe("fix the login");
  // Nothing older: the press is the field's own.
  expect(key(history, "ArrowUp", "fix the login", SENT)).toBeNull();
  expect(key(history, "ArrowDown", "fix the login", SENT)).toBe("add a test");
  expect(key(history, "ArrowDown", "add a test", SENT)).toBe("ship it");
  expect(key(history, "ArrowDown", "ship it", SENT)).toBe("");
  expect(key(history, "ArrowDown", "", SENT)).toBeNull();
});

it("leaves a draft alone, and an edit of a message brought back makes it a draft", () => {
  const history = new MessageHistory();
  expect(key(history, "ArrowUp", "half a thought", SENT)).toBeNull();
  expect(key(history, "ArrowUp", "", SENT)).toBe("ship it");
  expect(key(history, "ArrowUp", "ship it now", SENT)).toBeNull();
  expect(key(history, "ArrowDown", "ship it now", SENT)).toBeNull();
});

it("moves the caret within a longer message before going further", () => {
  const history = new MessageHistory();
  const sent = ["one", "first line\nsecond line"];
  const long = "first line\nsecond line";
  expect(key(history, "ArrowUp", "", sent)).toBe(long);
  // The caret at the end is on the last line: Up moves it.
  expect(key(history, "ArrowUp", long, sent)).toBeNull();
  expect(history.key(press("ArrowUp"), long, 3, 3, sent)).toBe("one");
  expect(history.key(press("ArrowDown"), "one", 0, 0, sent)).toBe(long);
  // On the first line, Down moves the caret to the last first.
  expect(history.key(press("ArrowDown"), long, 3, 3, sent)).toBeNull();
  expect(key(history, "ArrowDown", long, sent)).toBe("");
});

it("leaves modified keys to the field and skips repeats and empty messages", () => {
  const history = new MessageHistory();
  expect(key(history, "ArrowUp", "", SENT, { shiftKey: true })).toBeNull();
  expect(key(history, "ArrowUp", "", SENT, { metaKey: true })).toBeNull();
  expect(key(history, "ArrowUp", "", [])).toBeNull();
  const sent = ["a", "b", "b", " ", "b"];
  expect(key(history, "ArrowUp", "", sent)).toBe("b");
  expect(key(history, "ArrowUp", "b", sent)).toBe("a");
});

it("starts from the newest again after a send", () => {
  const history = new MessageHistory();
  key(history, "ArrowUp", "", SENT);
  key(history, "ArrowUp", "ship it", SENT);
  history.reset();
  expect(key(history, "ArrowUp", "", SENT)).toBe("ship it");
});

it("reads the person's own messages of a conversation", () => {
  const messages: AgentMessage[] = [
    { kind: "user_text", text: "fix it", from: "person" },
    { kind: "assistant_text", text: "on it" },
    { kind: "user_text", text: "Ovra: the copy is ready", from: "ovra" },
    { kind: "user_text", text: "from the lead", from: "coordinator" },
    { kind: "user_text", text: "and test it", from: "person" },
  ];
  expect(personMessages(messages)).toEqual(["fix it", "and test it"]);
});
