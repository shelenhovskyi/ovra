import { describe, expect, it } from "vitest";
import type { Activity } from "../lib/protocol";
import { turnLine } from "./turn";

describe("turnLine", () => {
  it("names the step the Coordinator runs, with the file in the project", () => {
    const doing: Activity = { name: "Read", call: { kind: "read", paths: ["/p/src/app.ts"] } };
    expect(turnLine({ reply_to: 1, text: "Looking.", doing }, "/p")).toBe("Reading src/app.ts");
  });

  it("says Thinking before its first words and Working after them", () => {
    expect(turnLine(null, "/p")).toBe("Thinking");
    expect(turnLine({ reply_to: 1, text: "", doing: null }, "/p")).toBe("Thinking");
    expect(turnLine({ reply_to: 1, text: "Bugs sorted. Now the backend…", doing: null }, "/p")).toBe("Working");
  });
});
