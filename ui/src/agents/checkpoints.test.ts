import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { AgentMessage } from "../lib/protocol";
import { resultText, turnsOf, undoneTurns } from "./checkpoints";
import Transcript from "./Transcript.svelte";

const person = (text: string): AgentMessage => ({ kind: "user_text", text, from: "person" });
const ovra = (text: string): AgentMessage => ({ kind: "user_text", text, from: "ovra" });
const said = (text: string): AgentMessage => ({ kind: "assistant_text", text });
const NOTE = "The files were set back to how they were before your turn 2; changes from turns 2 to 3 are undone.";

/** Four turns; the fourth carries the note of a go-back to turn 2. */
const four = [
  person("Write one"),
  said("Wrote one."),
  person("Write two"),
  said("Wrote two."),
  person("Write three"),
  said("Wrote three."),
  ovra(NOTE),
  person("Write two again"),
  said("Wrote it."),
];

describe("turns", () => {
  it("counts each run of user texts as one turn, as the core does", () => {
    const turns = turnsOf([said("Hello"), ...four]);
    expect([...turns.values()]).toEqual([1, 1, 2, 2, 3, 3, 4, 4, 4]);
  });

  it("marks every turn from the one gone back to while no message was sent since", () => {
    expect(undoneTurns(four.slice(0, 6), 2, true)).toEqual({ from: 2, to: 3 });
    expect(undoneTurns(four.slice(0, 6), null, false)).toBeNull();
  });

  it("ends the undone turns at the message that carried Ovra's note", () => {
    expect(undoneTurns(four, 2, false)).toEqual({ from: 2, to: 3 });
    // Gone back again before sending: every turn from it on.
    expect(undoneTurns(four, 2, true)).toEqual({ from: 2, to: 4 });
  });

  it("reads the last go-back from the transcript, and its undo takes it away", () => {
    const back: AgentMessage = { kind: "went_back", turn: 2 };
    const three = four.slice(0, 6);
    expect(undoneTurns([...three, back], null, false)).toEqual({ from: 2, to: 3 });
    // After the next message, the fold ends where the go-back was.
    expect(undoneTurns([...three, back, person("Again"), said("Done.")], null, false)).toEqual({ from: 2, to: 3 });
    expect(undoneTurns([...three, back, { kind: "went_back_undone" }], 2, true)).toBeNull();
  });

  it("says what was done in plain words", () => {
    expect(resultText(["two.txt"], ["notes.md"], false)).toBe(
      "Set back: two.txt. Kept as they are (changed since): notes.md.",
    );
    expect(resultText([], [], false)).toBe("Nothing to set back: no file has only the agent's changes.");
    expect(resultText(["two.txt"], [], true)).toBe("Put back: two.txt.");
  });
});

describe("Transcript", () => {
  let app: Record<string, unknown> | null = null;
  afterEach(() => {
    if (app) unmount(app);
    app = null;
    document.body.replaceChildren();
  });

  const backs = () => [...document.querySelectorAll<HTMLButtonElement>("[data-testid=back-message]")];

  it("offers Go back to here in the bar of the person's message of each kept turn, and goes back at once", () => {
    const ongoback = vi.fn();
    app = mount(Transcript, {
      target: document.body,
      props: { messages: four.slice(0, 6), checkpoints: new Set([2, 3]), ongoback },
    });
    flushSync();
    // Turn 1 was dropped: no button on it.
    expect(backs()).toHaveLength(2);
    // No question: the fold's Undo takes it back.
    backs()[1]?.click();
    expect(ongoback).toHaveBeenCalledWith(3, "Write three");
  });

  it("folds the undone turns into one line that opens them, with Undo", () => {
    const onundo = vi.fn();
    app = mount(Transcript, {
      target: document.body,
      props: { messages: four, undone: { from: 2, to: 3 }, onundo },
    });
    flushSync();
    const rows = [...document.querySelectorAll<HTMLElement>("[data-testid=transcript] > ol > li")];
    expect(rows.map((li) => (li.classList.contains("undone") ? "undone" : li.textContent?.trim()))).toEqual([
      "You Write one",
      "Agent Wrote one.",
      "4 later messages (undone)Undo",
      "undone",
      "undone",
      "undone",
      "undone",
      expect.stringContaining("The files were set back"),
      "You Write two again",
      "Agent Wrote it.",
    ]);
    // The undone rows hide until the fold opens (CSS: `.entries:not(.show-undone) > .undone`).
    const list = document.querySelector("[data-testid=transcript] > ol");
    const fold = document.querySelector<HTMLElement>("[data-testid=set-back-divider]");
    expect(list?.classList.contains("show-undone")).toBe(false);
    fold?.querySelector<HTMLButtonElement>("[aria-expanded]")?.click();
    flushSync();
    expect(list?.classList.contains("show-undone")).toBe(true);
    document.querySelector<HTMLButtonElement>("[data-testid=undo-go-back]")?.click();
    expect(onundo).toHaveBeenCalledOnce();
  });

  it("offers Send from here when editing an earlier message, not the latest", () => {
    const onsendfrom = vi.fn();
    app = mount(Transcript, {
      target: document.body,
      props: { messages: four.slice(0, 4), checkpoints: new Set([1, 2]), onedit: vi.fn(), onsendfrom },
    });
    flushSync();
    const edit = (n: number) => {
      document.querySelectorAll<HTMLButtonElement>("[data-testid=edit-message]")[n]?.click();
      flushSync();
    };
    const sendFrom = () => document.querySelector<HTMLButtonElement>("[data-testid=edit-send-from]");
    edit(1);
    expect(sendFrom()).toBeNull();
    document.querySelector<HTMLButtonElement>(".edit-acts .btn.quiet")?.click();
    flushSync();
    edit(0);
    const field = document.querySelector<HTMLTextAreaElement>("[data-testid=edit-field]");
    if (!field) throw new Error("no field");
    field.value = "Write uno";
    field.dispatchEvent(new Event("input", { bubbles: true }));
    sendFrom()?.click();
    flushSync();
    expect(onsendfrom).toHaveBeenCalledWith(1, "Write uno");
    expect(document.querySelector("[data-testid=edit-field]")).toBeNull();
  });
});
