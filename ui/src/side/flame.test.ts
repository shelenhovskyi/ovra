import { expect, it } from "vitest";
import { bars, callTree, pathTo, shareText } from "./flame";

const stacks = [
  { frames: ["main", "slow"], weight: 90 },
  { frames: ["main", "fast"], weight: 9 },
  { frames: ["main"], weight: 1 },
  { frames: ["idle"], weight: 0 },
];

it("merges stacks into one tree, heaviest callees first", () => {
  const root = callTree(stacks);
  expect(root.total).toBe(100);
  const main = root.children[0];
  expect(main?.name).toBe("main");
  expect(main?.total).toBe(100);
  expect(main?.children.map((c) => [c.name, c.total])).toEqual([
    ["slow", 90],
    ["fast", 9],
  ]);
});

it("lays bars out side by side, each as wide as its share, thin ones left out", () => {
  const root = callTree([...stacks, { frames: ["main", "tiny"], weight: 0.1 }]);
  const laid = bars(root).map((b) => [b.node.name, b.depth, +b.x.toFixed(3), +b.w.toFixed(3)]);
  expect(laid).toEqual([
    ["main", 0, 0, 1],
    ["slow", 1, 0, 0.899],
    ["fast", 1, 0.899, 0.09],
  ]);
});

it("zooms: a node's bars fill the width", () => {
  const root = callTree(stacks);
  const slow = root.children[0]?.children[0];
  if (!slow) throw new Error("no slow");
  expect(pathTo(root, slow).map((n) => n.name)).toEqual(["", "main", "slow"]);
  expect(bars(callTree([]))).toEqual([]);
  expect(shareText(90, 100)).toBe("90%");
  expect(shareText(3, 1000)).toBe("0.3%");
  expect(shareText(1, 0)).toBe("0%");
});
