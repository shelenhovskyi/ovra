import { describe, expect, it } from "vitest";
import type { PolicyRule } from "../lib/protocol";
import { folderName, folderProblem, foldersOf, withFolder } from "./folders";

const DOCS = "/Users/me/Projects/docs";
const bash: PolicyRule = { tool: "Bash", match: "npm test", action: "auto" };

describe("folder levels", () => {
  it("makes each level of its rules and reads it back", () => {
    for (const level of ["read", "ask_write", "write"] as const) {
      const rules = withFolder([bash], DOCS, level);
      expect(foldersOf(rules)).toEqual([{ folder: DOCS, level }]);
      expect(rules[0]).toEqual(bash);
    }
    expect(withFolder([bash], DOCS, "read")).toEqual([
      bash,
      { tool: "ReadFolder", match: DOCS, action: "auto" },
      { tool: "WriteFolder", match: DOCS, action: "deny" },
    ]);
    expect(withFolder([bash], DOCS, "ask_write")).toEqual([bash, { tool: "ReadFolder", match: DOCS, action: "auto" }]);
  });

  it("changes a level in place and removes a folder with all its rules", () => {
    const rules = [...withFolder([], DOCS, "write"), bash];
    expect(withFolder(rules, DOCS, "read")).toEqual([...withFolder([], DOCS, "read"), bash]);
    expect(withFolder(rules, DOCS, null)).toEqual([bash]);
  });

  it("reads a deny as Read only, whatever else names the folder", () => {
    const rules: PolicyRule[] = [
      { tool: "WriteFolder", match: DOCS, action: "deny" },
      { tool: "WriteFolder", match: DOCS, action: "auto" },
    ];
    expect(foldersOf(rules)).toEqual([{ folder: DOCS, level: "read" }]);
  });
});

describe("folderProblem", () => {
  it("takes a plain folder below the home folder", () => {
    expect(folderProblem(DOCS)).toBeNull();
    expect(folderProblem("C:\\Users\\me\\docs")).toBeNull();
    expect(folderProblem("/var/home/me/docs")).toBeNull();
  });

  it.each([
    "docs",
    "~/Projects/docs",
    "/Users/me",
    "/",
    `${DOCS}/`,
    "/Users/me/.ssh",
    "/Users/me/Projects/*",
    "/Users/me/Projects/../x",
    "/run/user/1000",
    "/var/lib/docker",
    "/var/home/me",
    "/Users/me/Library/Keychains",
    "C:\\Users\\me\\AppData\\Roaming",
  ])("refuses %s", (folder) => {
    expect(folderProblem(folder)).not.toBeNull();
  });
});

it("names a folder by its last name", () => {
  expect(folderName(DOCS)).toBe("docs");
});
