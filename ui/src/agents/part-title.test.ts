import { describe, expect, it } from "vitest";
import { partTitle, spawnedTitle } from "./part-title";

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

describe("spawnedTitle", () => {
  it("reads a spawn call's title as the core names the part", () => {
    expect(spawnedTitle("  Check the pay\u202ewall against Fig\u200bma\nand more")).toBe(
      "Check the paywall against Figma",
    );
    expect(spawnedTitle(" \u200b ")).toBeUndefined();
    expect(spawnedTitle(undefined)).toBeUndefined();
    expect(spawnedTitle("x".repeat(90))).toBe(`${"x".repeat(80)}…`);
  });
});
