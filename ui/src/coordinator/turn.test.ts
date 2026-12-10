import { describe, expect, it } from "vitest";
import type { Activity } from "../lib/protocol";
import { turnLine } from "./turn";

describe("turnLine", () => {
  it("says what the Coordinator does in plain words, never the command or file", () => {
    const read: Activity = { name: "Read", call: { kind: "read", paths: ["/p/src/app.ts"] } };
    expect(turnLine({ reply_to: 1, text: "Looking.", doing: read })).toBe("Looking through the project");
    const run: Activity = { name: "Bash", call: { kind: "execute", command: "cat a.swift && grep -rn x ." } };
    expect(turnLine({ reply_to: 1, text: "", doing: run })).toBe("Checking");
    expect(turnLine({ reply_to: 1, text: "", doing: { name: "Mystery", call: { kind: "other" } } })).toBe("Working");
  });

  it("says Thinking before its first words and Working after them", () => {
    expect(turnLine(null)).toBe("Thinking");
    expect(turnLine({ reply_to: 1, text: "", doing: null })).toBe("Thinking");
    expect(turnLine({ reply_to: 1, text: "Bugs sorted. Now the backend…", doing: null })).toBe("Working");
  });
});
