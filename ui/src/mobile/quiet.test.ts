import { describe, expect, it } from "vitest";
import { clock, minutes } from "./quiet";

describe("quiet hours times", () => {
  it("turns minutes into a time field's value and back", () => {
    expect(clock(23 * 60)).toBe("23:00");
    expect(clock(8 * 60 + 5)).toBe("08:05");
    expect(minutes("08:05")).toBe(485);
    expect(minutes("00:00")).toBe(0);
  });

  it("refuses what is not a time", () => {
    expect(minutes("")).toBeNull();
    expect(minutes("24:00")).toBeNull();
    expect(minutes("7:00")).toBeNull();
  });
});
