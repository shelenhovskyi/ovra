import { describe, expect, it } from "vitest";
import { MAX_ROWS, parseTable, shapeOf } from "./copy-file";

describe("copy-file", () => {
  it("draws images and new tables, never a deleted file or a changed table", () => {
    expect(shapeOf("out/plot.PNG", "added")).toBe("image");
    expect(shapeOf("logo.svg", "added")).toBe("image");
    expect(shapeOf("logo.svg", "modified")).toBeNull();
    expect(shapeOf("out/result.csv", "added")).toBe("table");
    expect(shapeOf("out/result.tsv", "added")).toBe("table");
    expect(shapeOf("out/result.csv", "modified")).toBeNull();
    expect(shapeOf("out/plot.png", "deleted")).toBeNull();
    expect(shapeOf("src/a.ts", "added")).toBeNull();
  });

  it("reads quoted fields, CRLF and tabs, and counts rows past the limit", () => {
    expect(parseTable('name,note\r\n"Smith, J","said ""hi""\nthen left"\n2,x', "a.csv")).toEqual({
      head: ["name", "note"],
      rows: [
        ["Smith, J", 'said "hi"\nthen left'],
        ["2", "x"],
      ],
      more: 0,
    });
    expect(parseTable("a\tb\n1\t2\n", "a.tsv").rows).toEqual([["1", "2"]]);
    const long = ["n", ...Array.from({ length: MAX_ROWS + 5 }, (_, i) => String(i))].join("\n");
    const table = parseTable(long, "a.csv");
    expect([table.rows.length, table.more]).toEqual([MAX_ROWS, 5]);
  });
});
