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
  const rows = [...document.querySelectorAll<HTMLButtonElement>("[data-testid=report-sections] button")];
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
    "Done.\n\n## Needs you\n- Which one?\n\n## Ready to start\n1. Fix the race\n2. Fix the test\n\n## A. Look\nFine.";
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
