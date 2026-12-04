import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import AgentText from "./AgentText.svelte";

afterEach(() => {
  vi.useRealTimers();
  document.body.replaceChildren();
});

it("renders streaming text at once, then at most every 100 ms with the latest text", () => {
  vi.useFakeTimers();
  const props = $state({ text: "First", streaming: true });
  const app = mount(AgentText, { target: document.body, props });
  flushSync();
  const shown = () => document.querySelector("[data-testid=agent-text]")?.textContent;
  expect(shown()).toBe("First");
  props.text = "First **two**";
  flushSync();
  props.text = "First **two** three";
  flushSync();
  // Each delta would render the whole text again: they wait for the next turn.
  expect(shown()).toBe("First");
  vi.advanceTimersByTime(100);
  flushSync();
  expect(shown()).toBe("First two three");
  expect(document.querySelector("strong")?.textContent).toBe("two");
  // The complete message shows as soon as it arrives.
  props.text = "Done.";
  props.streaming = false;
  flushSync();
  expect(shown()).toBe("Done.");
  unmount(app);
});

it("shows a finished report as its result and sections, Needs you open, the rest on press", () => {
  const onlink = vi.fn();
  const text =
    "All 33 archives are new.\n\n## Needs you\n- Which prototype is the latest? (#24)\n\n## Ready to start\nItems 6 and 7.\n\n## A. Create\nLook fixes only.\n\n- #32 see `Record/RecordAppearance.swift:12`";
  const app = mount(AgentText, { target: document.body, props: { text, onlink } });
  flushSync();
  const rows = [...document.querySelectorAll<HTMLButtonElement>("[data-testid=report-sections] h5 button")];
  expect(rows.map((b) => [b.textContent?.replace(/\s+/g, " ").trim(), b.getAttribute("aria-expanded")])).toEqual([
    ["Needs you 1 question", "true"],
    ["A. Create Look fixes only.", "false"],
  ]);
  expect(document.body.textContent).toContain("Which prototype is the latest?");
  // Folded, the rest stays in the page for find in the conversation, hidden.
  const folded = [...document.querySelectorAll<HTMLElement>("[data-testid=report-sections] .body")];
  expect(folded.map((b) => b.hidden)).toEqual([false, true]);
  expect(folded[1]?.textContent).toContain("#32");
  // A section that is only its line has nothing to open: no button.
  expect(document.querySelector("[data-testid=report-sections] .row")?.textContent).toContain("Items 6 and 7.");
  rows[1]?.click();
  flushSync();
  document.querySelector<HTMLElement>("a.file")?.click();
  expect(onlink).toHaveBeenCalledWith("Record/RecordAppearance.swift:12");
  unmount(app);
});

it("offers Answer in reply on Needs you and Start as tasks on Ready to start, only when given", () => {
  const text =
    "Done.\n\n## Needs you\nWhich one?\n\n## Ready to start\n1. Fix the race\n2. Fix the test\n\n## A. Look\nFine.";
  const bare = mount(AgentText, { target: document.body, props: { text } });
  flushSync();
  expect(document.querySelector("[data-testid=report-answer], [data-testid=report-start]")).toBeNull();
  unmount(bare);
  const onanswer = vi.fn();
  const onstart = vi.fn();
  const app = mount(AgentText, { target: document.body, props: { text, onanswer, onstart } });
  flushSync();
  const actions = [...document.querySelectorAll<HTMLButtonElement>(".action")];
  expect(actions.map((b) => [b.dataset.testid, b.textContent?.trim()])).toEqual([
    ["report-answer", "Answer in reply"],
    ["report-start", "Start as tasks"],
  ]);
  actions[0]?.click();
  actions[1]?.click();
  expect([onanswer.mock.calls.length, onstart.mock.calls.length]).toEqual([1, 1]);
  unmount(app);
});

it("shows a report with Status as its first line, chips and the rest under Details", () => {
  const text =
    "Simulator started, but I cannot show its window.\n\nThe worker did not find Simulator.app.\n\n## Status\n- done: Simulator started\n- failed: Simulator.app not found";
  const app = mount(AgentText, { target: document.body, props: { text } });
  flushSync();
  expect(document.querySelector("[data-testid=report-first]")?.textContent?.trim()).toBe(
    "Simulator started, but I cannot show its window.",
  );
  const chips = [...document.querySelectorAll("[data-testid=report-status] [role=listitem]")].map((li) =>
    li.textContent?.replace(/\s+/g, " ").trim(),
  );
  expect(chips).toEqual(["done: Simulator started", "failed: Simulator.app not found"]);
  const rest = document.querySelector<HTMLElement>(".rest");
  expect(rest?.hidden).toBe(true);
  expect(rest?.textContent).toContain("Simulator.app");
  document.querySelector<HTMLButtonElement>("[data-testid=report-details]")?.click();
  flushSync();
  expect(rest?.hidden).toBe(false);
  // No sections left to draw: no empty frame.
  expect(document.querySelector("[data-testid=report-sections]")).toBeNull();
  unmount(app);
});

it("shows a Needs you list as numbered cards; answers go as one quoted message once all have one", () => {
  const onsend = vi.fn();
  const onreply = vi.fn();
  const text =
    "Two things.\n\n## Needs you\n- Sign in on the simulator. Use the dev account.\n- Full flow or creation only?";
  const app = mount(AgentText, { target: document.body, props: { text, onsend, onreply, onanswer: () => {} } });
  flushSync();
  // The cards answer: no "Answer in reply" besides them.
  expect(document.querySelector("[data-testid=report-answer]")).toBeNull();
  const cards = [...document.querySelectorAll("[data-testid=needs-card]")];
  expect(cards.map((c) => c.querySelector(".title")?.textContent?.trim())).toEqual([
    "1. Sign in on the simulator.",
    "2. Full flow or creation only?",
  ]);
  document.querySelector<HTMLButtonElement>("[data-testid=needs-reply]")?.click();
  expect(onreply).toHaveBeenCalledWith("Sign in on the simulator. Use the dev account.");
  const answer = (n: number, words: string) => {
    const field = document.querySelector<HTMLInputElement>(`[aria-label="Answer ${n}"]`);
    if (!field) throw new Error(`no field ${n}`);
    field.value = words;
    field.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    field.form?.requestSubmit();
    flushSync();
  };
  answer(1, "Done");
  expect(onsend).not.toHaveBeenCalled();
  expect(document.querySelector("[data-testid=needs-send]")?.textContent).toBe("Send 1 answer now");
  answer(2, "Full flow");
  expect(onsend).toHaveBeenCalledWith(
    "> Sign in on the simulator. Use the dev account.\n\nDone\n\n> Full flow or creation only?\n\nFull flow",
  );
  unmount(app);
});

it("shows a Needs you card a later message quoted as answered", () => {
  const text = "Two things.\n\n## Needs you\n- Sign in on the simulator.\n- Full flow or creation only?";
  const answered = [{ quote: "Full flow or creation only?", answer: "Creation only" }];
  const app = mount(AgentText, { target: document.body, props: { text, answered } });
  flushSync();
  const chips = [...document.querySelectorAll("[data-testid=needs-answered]")];
  expect(chips.map((c) => c.textContent?.replace(/\s+/g, " ").trim())).toEqual([
    "2 Full flow or creation only? Creation only",
  ]);
  // Not the answer the agent waits on: no field to answer in.
  expect(document.querySelector("[data-testid=needs-card] input")).toBeNull();
  unmount(app);
});
