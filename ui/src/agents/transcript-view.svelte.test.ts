import { expect, it } from "vitest";
import type { AgentMessage, AgentStatus } from "../lib/protocol";
import { clip, type TranscriptInput, TranscriptModel } from "./transcript-view.svelte";

/** A model over props the test changes, as the component's props change. */
function model(props: Partial<TranscriptInput> & { messages: AgentMessage[] }) {
  const input = $state<TranscriptInput>({
    agent: "Claude",
    bursts: false,
    status: null,
    newFrom: null,
    undone: null,
    waits: false,
    waitsSince: null,
    askedAt: () => null,
    shots: false,
    plays: () => false,
    ...props,
  });
  return { input, view: new TranscriptModel(() => input) };
}

const person = (text: string, at_ms?: number): AgentMessage => ({
  kind: "user_text",
  text,
  from: "person",
  ...(at_ms === undefined ? {} : { at_ms }),
});
const answer = (text: string, at_ms?: number): AgentMessage => ({
  kind: "assistant_text",
  text,
  ...(at_ms === undefined ? {} : { at_ms }),
});
const usage = { input_tokens: 1, output_tokens: 1, cost_micro_usd: null };
const said = (n: number, name = "Message"): AgentMessage[] =>
  Array.from({ length: n }, (_, i) => person(`${name} ${i}`));
/** The person's words of each drawn entry. */
const texts = (view: TranscriptModel) =>
  view.drawn.map((e) => (e.kind === "message" && "text" in e.message ? e.message.text : e.kind));

it("draws a long conversation's last 60 entries, older ones on request, and another conversation at its end", () => {
  const { input, view } = model({ messages: said(150) });
  view.warmAll();
  expect(texts(view)).toHaveLength(60);
  expect(texts(view)[0]).toBe("Message 90");
  // New messages join below; the first drawn one stays.
  input.messages = [...input.messages, person("Message 150")];
  expect(texts(view)).toHaveLength(61);
  expect(texts(view)[0]).toBe("Message 90");
  view.showEarlier();
  expect(texts(view)[0]).toBe("Message 30");
  view.showEarlier();
  expect(texts(view)).toHaveLength(151);
  expect(view.from).toBe(0);
  input.messages = said(100, "Other");
  view.warmAll();
  expect(texts(view)[0]).toBe("Other 40");
});

it("opens with a screen of entries and draws the rest of its first 60 a step at a time", () => {
  const { input, view } = model({ messages: said(150) });
  view.warmSoon();
  expect(texts(view)).toHaveLength(15);
  expect(texts(view)[0]).toBe("Message 135");
  const head = input.messages[0];
  let steps = 0;
  while (view.warmMore(head)) steps++;
  expect(steps).toBe(3);
  expect(texts(view)[0]).toBe("Message 90");
  // Another conversation stops the steps of the one before.
  input.messages = said(150, "Other");
  view.warmSoon();
  expect(view.warmMore(head)).toBe(false);
});

it("drops the oldest drawn entries while it follows the end, never while the person reads up", () => {
  const { input, view } = model({ messages: said(100) });
  view.warmAll();
  expect(view.from).toBe(40);
  input.messages = [...input.messages, ...said(60)];
  view.trimTop(false);
  expect(view.drawn).toHaveLength(120);
  input.messages = [...input.messages, ...said(1)];
  view.trimTop(true);
  expect(view.drawn).toHaveLength(121);
  view.trimTop(false);
  expect(view.drawn).toHaveLength(60);
  expect(view.from).toBe(101);
});

it("keeps a long output's start and end, where the error is, and leaves out the middle", () => {
  const output = `Traceback (most recent call last):\n${"  frame\n".repeat(400)}KeyError: 'price'\n`;
  const shown = clip(output);
  expect(shown.startsWith("Traceback")).toBe(true);
  expect(shown).toContain("characters left out");
  expect(shown.trimEnd().endsWith("KeyError: 'price'")).toBe(true);
  expect(clip("short")).toBe("short");
});

it("offers Retry on the error that ended the last turn, not on one later messages answered", () => {
  const ended = model({
    messages: [person("Fix it"), { kind: "error", message: "Limit" }, { kind: "turn_end", usage }],
  }).view;
  expect(ended.lastError).toBeDefined();
  const answered = model({ messages: [{ kind: "error", message: "Overloaded" }, person("Go on")] }).view;
  expect(answered.lastError).toBeUndefined();
});

it("says why the session failed only when its transcript does not end with the error", () => {
  const status: AgentStatus = { state: "failed", message: "API Error: 529 Overloaded" };
  const { input, view } = model({ messages: [person("Fix the build")], status });
  expect(view.failure).toBe("API Error: 529 Overloaded");
  input.messages = [...input.messages, { kind: "error", message: "API Error: 529 Overloaded" }];
  expect(view.failure).toBeNull();
});

it("puts New above the first message not seen, until the person writes after it", () => {
  const { input, view } = model({ messages: [person("Fix it"), answer("On it."), answer("Fixed.")], newFrom: 2 });
  expect(view.newAt).toBe(2);
  input.messages = [...input.messages, person("Thanks")];
  expect(view.newAt).toBe(-1);
});

it("puts what waits before the first message after it began to wait, else after them all", () => {
  const { input, view } = model({
    messages: [person("Fix it", 10), answer("Asking", 20), person("Also this", 40)],
    waits: true,
    waitsSince: 30,
  });
  expect(view.waitsAt).toBe(2);
  input.waitsSince = null;
  expect(view.waitsAt).toBe(-1);
  input.waitsSince = 30;
  input.waits = false;
  expect(view.waitsAt).toBe(-1);
});

it("moves what waits under the agent's later answer that asks again, as when the person asks what waits", () => {
  // Owner, 2026-12-11: "repeat my questions" got "Three questions wait" and no card under it; they stood far up.
  const asked = [person("Fix it", 10), answer("Asking", 20), person("Also this", 40), answer("On it.", 50)];
  const again = "Here is what waits.\n\n## Needs you\nStill waiting: 3 earlier.";
  const { input, view } = model({
    messages: [...asked, person("Repeat my questions", 60), answer(again, 70), person("Thanks", 80)],
    waits: true,
    waitsSince: 30,
  });
  expect(texts(view)[view.waitsAt]).toBe("Thanks");
  // An answer with no Needs you leaves them where they were asked.
  input.messages = [...asked, person("Repeat my questions", 60), answer("Three questions wait.", 70)];
  expect(view.waitsAt).toBe(2);
  // A Needs you before they were asked moves nothing.
  input.messages = [person("Fix it", 10), answer(again, 20), person("Also this", 40)];
  expect(view.waitsAt).toBe(2);
});

it("reads out the agent's last words, named and cut short", () => {
  const { input, view } = model({ messages: [person("Hi"), answer("**Done.**")] });
  expect(view.spoken).toBe("Claude: Done.");
  input.messages = [...input.messages, answer("x".repeat(400))];
  expect(view.spoken).toHaveLength("Claude: ".length + 301);
});

it("knows each turn's first message of the person and counts the undone turns' words", () => {
  const messages: AgentMessage[] = [
    person("One"),
    answer("A"),
    { kind: "turn_end", usage },
    person("Two"),
    person("Two more"),
    answer("B"),
    { kind: "turn_end", usage },
  ];
  const { view } = model({ messages, undone: { from: 2, to: 2 } });
  expect([...view.opens].map((m) => (m.kind === "user_text" ? m.text : ""))).toEqual(["One", "Two"]);
  expect(view.lastTurn).toBe(2);
  expect(view.undoneCount).toBe(3);
  expect(view.isUndone(2)).toBe(true);
  expect(view.isUndone(1)).toBe(false);
});
