import { expect, it } from "vitest";
import type { ReviewItem } from "../lib/protocol";
import { agentFiles, commonFolder, inCopies, listTitle } from "./whose";

const item = (over: Partial<ReviewItem>): ReviewItem =>
  ({
    id: "r",
    project: "p1",
    session: "s1",
    mode: "direct",
    state: "open",
    files: [],
    not_copied: [],
    ...over,
  }) as ReviewItem;
const file = (path: string, by: "agent" | "outside" | "both" = "agent") =>
  ({ path, by }) as ReviewItem["files"][number];

it("names whose the folder's changes are and counts the work in task copies", () => {
  const items = [
    item({ session: "d", files: [file("a.ts"), file("mine.ts", "outside")] }),
    item({ session: "d2", project: "p2", files: [file("x.ts")] }),
    item({ session: "w1", mode: "isolated", files: [file("b.ts"), file("c.ts"), file("o.ts", "outside")] }),
    item({ session: "w2", mode: "isolated", state: "partly_approved", not_copied: ["d.ts"] }),
    item({ session: "w3", mode: "isolated", state: "approved", files: [file("e.ts")] }),
  ];
  const owners = agentFiles(items, "p1", (id) => `Task ${id}`);
  expect([...owners]).toEqual([["a.ts", "Task d"]]);
  expect(inCopies(items, "p1")).toEqual([
    { session: "w1", files: 2 },
    { session: "w2", files: 1 },
  ]);

  expect(listTitle(["mine.ts"], owners)).toBe("Yours, not committed");
  expect(listTitle(["a.ts"], owners)).toBe("Task d, not committed");
  expect(listTitle(["a.ts", "mine.ts"], owners)).toBe("Not committed");

  expect(commonFolder(["x/y/a.md", "x/y/b.md"])).toBe("x/y");
  expect(commonFolder(["x/a.md", "b.md"])).toBeNull();
  expect(commonFolder(["a.md", "b.md"])).toBeNull();
});
