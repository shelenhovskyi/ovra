import { describe, expect, it } from "vitest";
import type { BoardEntry } from "../lib/protocol";
import { authorName, covers, held, whoChanges } from "./describe";

const lint = { kind: "worker", name: "lint" } as const;
const entries: BoardEntry[] = [
  { id: "b1", author: lint, body: { kind: "claim", worker: "lint", paths: ["src/a.ts", "src/b.ts"], note: "rename" } },
  { id: "b2", author: { kind: "coordinator" }, body: { kind: "claim", worker: "docs", paths: ["docs/"], note: "" } },
  { id: "b3", author: lint, body: { kind: "question", to: { kind: "person" }, text: "Keep the old flag?" } },
  { id: "b4", author: { kind: "person" }, body: { kind: "answer", question: "b3", text: "No." } },
  { id: "b5", author: lint, body: { kind: "release", worker: "lint", paths: ["src/a.ts"] } },
];

describe("board entries in words", () => {
  it("names who wrote an entry", () => {
    expect(entries.map((e) => authorName(e.author))).toEqual(["lint", "Coordinator", "lint", "You", "lint"]);
  });

  it("keeps what each worker holds after it gives some back", () => {
    expect([...held(entries)]).toEqual([
      ["lint", ["src/b.ts"]],
      ["docs", ["docs/"]],
    ]);
  });

  it("matches claims as the core does", () => {
    expect(covers("src/*.ts", "src/a.ts")).toBe(true);
    expect(covers("src/*.ts", "src/x/a.ts")).toBe(false);
    expect(covers("src/**", "src/x/a.ts")).toBe(true);
    expect(covers("docs/", "docs")).toBe(true);
    expect(covers("docs/", "docs/a.md")).toBe(true);
    expect(covers("docs/", "docsx/a.md")).toBe(false);
    expect(covers("a+b(1).md", "a+b(1).md")).toBe(true);
    expect(covers("a.md", "aXmd")).toBe(false);
  });

  it("lists who changes what, where two workers meet first", () => {
    const rows = whoChanges(entries, [
      { worker: "docs", paths: ["src/b.ts", "docs/guide.md"] },
      { worker: "lint", paths: ["src/c.ts"] },
    ]);
    expect(rows).toEqual([
      { path: "src/b.ts", claims: ["lint"], changes: ["docs"], overlap: true },
      { path: "docs/guide.md", claims: ["docs"], changes: ["docs"], overlap: false },
      { path: "src/c.ts", claims: [], changes: ["lint"], overlap: false },
    ]);
    // A claim no change falls under shows as itself.
    expect(whoChanges(entries, []).map((r) => r.path)).toEqual(["docs/", "src/b.ts"]);
  });

  it("orders the holders of a file by claim, as the core does", () => {
    const claim = (id: string, worker: string, path: string): BoardEntry => ({
      id,
      author: { kind: "coordinator" },
      body: { kind: "claim", worker, paths: [path], note: "" },
    });
    // lint appears first, but docs claimed src/** before lint claimed src/a.ts.
    const board = [claim("c1", "lint", "README.md"), claim("c2", "docs", "src/**"), claim("c3", "lint", "src/a.ts")];
    expect(whoChanges(board, []).find((r) => r.path === "src/a.ts")?.claims).toEqual(["docs", "lint"]);
    // Given back and claimed again, a path counts from then.
    const again: BoardEntry[] = [
      claim("d1", "lint", "src/a.ts"),
      claim("d2", "docs", "src/a.ts"),
      { id: "d3", author: lint, body: { kind: "release", worker: "lint", paths: ["src/a.ts"] } },
      claim("d4", "lint", "src/a.ts"),
    ];
    expect(whoChanges(again, [])[0]?.claims).toEqual(["docs", "lint"]);
  });

  it("leaves out the claims of workers that ended or whose work was discarded", () => {
    const changes = [
      { worker: "docs", paths: ["src/b.ts"] },
      { worker: "lint", paths: [], active: false },
    ];
    expect(whoChanges(entries, changes)).toEqual([
      { path: "docs/", claims: ["docs"], changes: [], overlap: false },
      { path: "src/b.ts", claims: [], changes: ["docs"], overlap: false },
    ]);
    expect([...held(entries, new Set(["lint"]))]).toEqual([["docs", ["docs/"]]]);
  });
});
