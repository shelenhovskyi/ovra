import { afterAll, afterEach, beforeEach, expect, it, vi } from "vitest";
import { Workspace } from "../shell/workspace.svelte";
import { flashIfOpen } from "./open-agent";

let washed: string[] = [];

// Files share one document: the stand-in goes when the file ends.
const animate = HTMLElement.prototype.animate;
afterAll(() => {
  HTMLElement.prototype.animate = animate;
});
// jsdom has no animate(): each wash records the panel it lies over.
HTMLElement.prototype.animate = vi.fn(function (this: HTMLElement) {
  washed.push(this.parentElement?.dataset.testid ?? "");
  return { addEventListener() {} } as unknown as Animation;
});

beforeEach(() => {
  washed = [];
});
afterEach(() => {
  document.body.replaceChildren();
});

it("washes the centre when its chat is pressed again, and opens any other as ever", () => {
  document.body.appendChild(document.createElement("div")).dataset.testid = "centre-place";
  const workspace = new Workspace();
  workspace.openTask("a1");
  expect(flashIfOpen(workspace, "a1")).toBe(true);
  expect(washed).toEqual(["centre-place"]);
  expect(flashIfOpen(workspace, "t1")).toBe(false);
  expect(washed).toEqual(["centre-place"]);
});
