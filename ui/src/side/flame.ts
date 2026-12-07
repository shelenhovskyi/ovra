// The flame graph of an agent's profile (`profiles.list`,
// docs/specs/profiler.md): stacks merged into one call tree, laid out as an
// icicle, callers on top, each bar as wide as its share of the time.

import type { ProfileStack } from "../lib/protocol";

export type FlameNode = {
  name: string;
  /** Its weight with its callees'. */
  total: number;
  children: FlameNode[];
};

export type FlameBar = {
  node: FlameNode;
  depth: number;
  /** Left edge and width, as shares of the shown root (0..1). */
  x: number;
  w: number;
};

/** Merges the stacks into one tree under an unnamed root, heaviest callees first. */
export function callTree(stacks: readonly ProfileStack[]): FlameNode {
  const root: FlameNode = { name: "", total: 0, children: [] };
  const index = new Map<FlameNode, Map<string, FlameNode>>();
  for (const { frames, weight } of stacks) {
    root.total += weight;
    let at = root;
    for (const name of frames) {
      let kids = index.get(at);
      if (!kids) {
        kids = new Map();
        index.set(at, kids);
      }
      let next = kids.get(name);
      if (!next) {
        next = { name, total: 0, children: [] };
        kids.set(name, next);
        at.children.push(next);
      }
      next.total += weight;
      at = next;
    }
  }
  const sort = (n: FlameNode): void => {
    n.children.sort((a, b) => b.total - a.total);
    n.children.forEach(sort);
  };
  sort(root);
  return root;
}

/** Bars narrower than this share are left out: too thin to read or press. */
const NARROWEST = 0.004;
/** Rows below this depth are left out. */
const DEEPEST = 48;

/** The bars under `root` (its callees from depth 0), widest first per row. */
export function bars(root: FlameNode): FlameBar[] {
  const out: FlameBar[] = [];
  if (root.total <= 0) return out;
  const walk = (node: FlameNode, depth: number, x: number): void => {
    let left = x;
    for (const child of node.children) {
      const w = child.total / root.total;
      if (w < NARROWEST) break;
      out.push({ node: child, depth, x: left, w });
      if (depth + 1 < DEEPEST) walk(child, depth + 1, left);
      left += w;
    }
  };
  walk(root, 0, 0);
  return out;
}

/** The path from `root` to `node`, both included; empty when `node` is not under it. */
export function pathTo(root: FlameNode, node: FlameNode): FlameNode[] {
  if (root === node) return [root];
  for (const child of root.children) {
    const rest = pathTo(child, node);
    if (rest.length > 0) return [root, ...rest];
  }
  return [];
}

/** "42%" or "0.3%" of the whole run. */
export function shareText(part: number, whole: number): string {
  if (whole <= 0) return "0%";
  const p = (part / whole) * 100;
  return p >= 10 ? `${Math.round(p)}%` : `${p.toFixed(1)}%`;
}
