import { describe, expect, it } from "vitest";
import { settingWords } from "./words";

describe("settingWords", () => {
  it("says where tasks land and when Ovra merges as the card shows them", () => {
    expect(settingWords({ key: "lands", lands: "pull_request" })).toBe("Tasks end as: Pull request");
    expect(settingWords({ key: "lands" })).toBe("Tasks end as: Default");
    expect(settingWords({ key: "merge", merge: "ask" })).toBe("Merges pull requests: Ask me");
    expect(settingWords({ key: "merge", merge: "unless_risky" })).toBe(
      "Merges pull requests: When checks pass, unless risky",
    );
    expect(settingWords({ key: "merge", merge: "when_green" })).toBe("Merges pull requests: When checks pass");
  });
});
