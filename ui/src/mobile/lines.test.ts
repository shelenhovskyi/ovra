import { describe, expect, it } from "vitest";
import type { AgentMessage } from "../lib/protocol";
import { lines } from "./lines";

const ovra = (text: string): AgentMessage => ({ kind: "user_text", text, from: "ovra" });

describe("phone conversation lines", () => {
  it("shows Ovra's notes to the lead as one quiet line, never as the person's words", () => {
    const got = lines(
      [
        { kind: "user_text", text: "Add an edit command", from: "person" },
        { kind: "assistant_text", text: "A worker is on it." },
        ovra(
          "Ovra: Worker add-edit asked for review and ended its turn.\nFor the coordinator: its agent_id is s2. Check with list_agents or read_output, then go on with the task.",
        ),
        ovra(
          'Ovra: New on your task\'s board.\n<board-entry id="b2" author="worker:add-edit" kind="claim" worker="add-edit">\nnotes.py\n</board-entry>',
        ),
        { kind: "assistant_text", text: "Done." },
      ],
      false,
    );
    expect(got.map((l) => l.kind)).toEqual(["you", "agent", "note", "agent"]);
    const note = got[2];
    expect(note?.kind === "note" && note.text).toBeTruthy();
    const text = note?.kind === "note" ? note.text : "";
    expect(text).not.toMatch(/agent_id|list_agents|board-entry|For the coordinator/);
    expect(text).toContain("add-edit");
  });

  it("keeps a run of steps on its own line before a note", () => {
    const got = lines(
      [
        { kind: "tool_use", id: "t1", name: "Read", input: { file_path: "notes.py" } },
        { kind: "tool_result", tool_use_id: "t1", output: "", is_error: false },
        ovra("Ovra: Worker docs asked for review and ended its turn."),
      ],
      false,
    );
    expect(got.map((l) => l.kind)).toEqual(["steps", "note"]);
  });
});
