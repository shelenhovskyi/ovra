import { describe, expect, it } from "vitest";
import type { DidAlone } from "./did-alone";
import { outline, placeOf } from "./outline";

const PROJECT = "/Users/me/Projects/ai-slides";

let seq = 100;
function step(why: "full" | "level", tool: string, input: string, session = "s1"): DidAlone {
  const verb = { Read: "Read", Write: "Wrote", Edit: "Edited", Bash: "Ran" }[tool] ?? "Used";
  return {
    seq: seq--,
    session,
    at: "17:00",
    full: "",
    verb,
    tool,
    input,
    why: why === "full" ? "Allowed by Full access" : "Its access level allows this",
  };
}

describe("placeOf", () => {
  it("reads a path from the project or a task's copy, and says a folder outside in words", () => {
    expect(placeOf(`${PROJECT}/slides/index.html`, [PROJECT])).toEqual({
      where: null,
      path: "slides/index.html",
      inside: true,
    });
    expect(placeOf(`${PROJECT}/.ovra-copies/fix-1/a.ts`, [PROJECT])).toEqual({
      where: null,
      path: "a.ts",
      inside: true,
    });
    expect(placeOf("/elsewhere/.ovra-copies/fix-1/a.ts", [PROJECT]).inside).toBe(false);
    expect(placeOf("/p/.ovra-copies/fix-1/a.ts", ["/p/.ovra-copies/fix-1"]).inside).toBe(true);
    expect(placeOf("/tmp/ba/gen.py", [PROJECT])).toEqual({
      where: "temporary folder",
      path: "ba/gen.py",
      inside: false,
    });
    expect(placeOf("/private/var/folders/x1/y2/T/a.png", [])).toEqual({
      where: "temporary folder",
      path: "a.png",
      inside: false,
    });
    expect(placeOf("/Users/me/Desktop/a.txt", [PROJECT])).toEqual({
      where: "home folder",
      path: "~/Desktop/a.txt",
      inside: false,
    });
    expect(placeOf("/etc/hosts", [PROJECT])).toEqual({ where: null, path: "/etc/hosts", inside: false });
    expect(placeOf(`${PROJECT}/../secrets/a`, [PROJECT]).inside).toBe(false);
  });
});

describe("outline", () => {
  it("puts what Full access allowed on top, folds the rest into one line, and leaves out tool lookups", () => {
    // The owner's screenshot (2026-12-07): 28 rows, 4 of them ToolSearch, 14 screenshot reads in /tmp.
    const shots = ["final4", "m2dark", "m4", "overview", "note", "S4b", "S6", "S5", "S4", "S3", "s3-1080", "s2-1080"];
    const rows: DidAlone[] = [
      step("level", "Write", `${PROJECT}/slides/before-after.html`, "s2"),
      step("level", "Write", `${PROJECT}/slides/one-idea.html`, "s3"),
      step("level", "ToolSearch", "select:mcp__ovra__claim", "s2"),
      step("full", "Write", "/tmp/ba/gen.py", "s2"),
      ...shots.map((s) => step("full", "Read", `/tmp/slidecheck/shots/${s}.png`)),
      step("full", "Read", "/tmp/slidecheck/shots/s2-1080.png"),
      step("full", "Read", "/tmp/slidecheck/shots/s1-1080.png"),
      step("level", "Write", `${PROJECT}/slides/a.html`),
      step("level", "Write", `${PROJECT}/slides/b.html`),
      step("level", "Read", `${PROJECT}/slides/index.html`),
      step("level", "Bash", "ls"),
    ];
    const view = outline(rows, [PROJECT]);
    expect(view.steps).toBe(rows.length - 1);
    expect(view.look.map((b) => [b.why, b.lines.map((l) => [l.verb, l.what, l.where, l.steps.length])])).toEqual([
      [
        "Allowed by Full access",
        [
          ["Wrote", "gen.py", "temporary folder", 1],
          // A file read twice counts once.
          ["Read 13 images", null, "temporary folder", 14],
        ],
      ],
    ]);
    expect(view.rest?.words).toBe("In the project: wrote 4 files, read 1, ran 1 command");
    expect(view.rest?.lines.map((l) => [l.verb, l.what])).toEqual([
      ["Wrote", "slides/before-after.html"],
      ["Wrote", "slides/one-idea.html"],
      ["Wrote 2 files", "slides/"],
      ["Read", "slides/index.html"],
      ["Ran", "ls"],
    ]);
  });

  it("says the folded line on its own when nothing needs a look", () => {
    const view = outline([step("level", "Bash", "cargo test"), step("level", "Read", "/tmp/x.log")], [PROJECT]);
    expect(view.look).toEqual([]);
    expect(view.rest?.words).toBe("Read 1 file, ran 1 command");
    expect(outline([step("level", "ToolSearch", "select:x")], []).rest).toBeNull();
    // A file outside the project is never said to be in it, and a file written then edited counts once.
    const box = step("full", "Bash", "git push");
    const outside = outline([box, step("level", "Read", "/etc/hosts")], [PROJECT]);
    expect(outside.rest?.words).toBe("Read 1 file");
    const twice = [box, step("level", "Write", `${PROJECT}/a.ts`), step("level", "Edit", `${PROJECT}/a.ts`)];
    expect(outline(twice, [PROJECT]).rest?.words).toBe("In the project: wrote 1 file");
  });
});
