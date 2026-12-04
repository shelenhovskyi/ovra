import { describe, expect, it } from "vitest";
import { partTitle } from "./part-title";

describe("partTitle", () => {
  it("names a part by its title once it has one, else by its id", () => {
    expect(partTitle("figma-check", { title: "Check the paywall against Figma", named: true })).toBe(
      "Check the paywall against Figma",
    );
    // A title Ovra took from the first prompt is no name yet.
    expect(partTitle("figma-check", { title: "Compare the paywall screens with", named: false })).toBe("figma-check");
    expect(partTitle("figma-check", { title: " ", named: true })).toBe("figma-check");
    expect(partTitle("figma-check", undefined)).toBe("figma-check");
  });
});
