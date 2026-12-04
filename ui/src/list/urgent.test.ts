import { describe, expect, it } from "vitest";
import type { Card } from "../home/cards";
import type { Word } from "../kit/status";
import { urgent } from "./urgent";

const card = (word: Word, parts: Word[] = []) =>
  ({ word, parts: parts.map((w, i) => ({ id: `p${i}`, name: `p${i}`, word: w })) }) as unknown as Card;

describe("urgent", () => {
  it("puts what waits for the person first, parts included", () => {
    expect(urgent([card("ready-for-review"), card("working", ["wants-approval"])])).toBe("wants-approval");
  });
  it("then ready, then working", () => {
    expect(urgent([card("working"), card("ready-for-review")])).toBe("ready-for-review");
    expect(urgent([card("kept"), card("working")])).toBe("working");
  });
  it("says nothing for a quiet project", () => {
    expect(urgent([card("kept"), card("stopped")])).toBeNull();
    expect(urgent([])).toBeNull();
  });
});
