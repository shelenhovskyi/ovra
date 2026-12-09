import { expect, it } from "vitest";
import { KINDS } from "./kinds";

it("draws no question mark in a kind's icon: that mark says a task asks the person", () => {
  // Lucide's question marks end in the same dot under the hook.
  for (const [kind, { svg }] of Object.entries(KINDS)) expect(svg, kind).not.toContain("M12 17h.01");
});
