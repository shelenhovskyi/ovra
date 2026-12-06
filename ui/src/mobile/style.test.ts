// The phone's look as rules: jsdom does not lay out, so these read the CSS.
import { readFileSync } from "node:fs";
import { expect, it } from "vitest";

const read = (file: string) => readFileSync(`${import.meta.dirname}/${file}`, "utf8");
const mobile = read("mobile.css");
const task = read("Task.svelte");
/** The declarations of the first rule whose selector is exactly `selector`. */
const rule = (css: string, selector: string) => {
  const at = css.indexOf(`${selector} {`);
  if (at < 0) throw new Error(`no rule ${selector}`);
  return css.slice(at, css.indexOf("}", at));
};

it("sizes text in rem, so a larger system font grows body, buttons and fields too", () => {
  for (const [name, css] of [
    ["mobile.css", mobile],
    ["Task.svelte", task],
    ["ApprovalCard.svelte", read("ApprovalCard.svelte")],
  ]) {
    const px = [...(css ?? "").matchAll(/font(?:-size)?:[^;]*\b\d+px[^;]*;/g)].map((m) => m[0]);
    expect(px, name).toEqual([]);
  }
});

it("makes every button at least 44 px tall, the small ones too", () => {
  for (const selector of [":is(.btn, #kit)", ":is(.btn, #kit).sm"]) {
    expect(rule(mobile, selector)).toContain("min-height: max(44px, 2.75rem)");
    expect(rule(mobile, selector)).toContain("height: auto");
  }
  expect(rule(mobile, ":is(.btn, #kit).icon")).toContain("min-width: max(44px, 2.75rem)");
});

it("edges every button but the primary at 3:1, quiet ones included", () => {
  const edged = rule(mobile, ':is(.btn, #kit):not(.primary, :disabled, [aria-disabled="true"], [aria-pressed="true"])');
  expect(edged).toContain("border-color: var(--ctl-edge");
});

it("lifts the reply box off what scrolls under it and keeps its bottom edge", () => {
  expect(rule(task, ".compose")).toContain("box-shadow: var(--card-shadow)");
  // The desk patch starts below the 1 px ring instead of covering it.
  expect(rule(task, ".compose::after")).toContain("inset: calc(100% + 1px) 0 auto");
});

it("tints your own messages in ink on the phone's desk", () => {
  expect(rule(task, ".you")).toContain("background: color-mix(in srgb, var(--accent) 14%, var(--s1))");
});

it("in the dark theme brightens secondary text and sheet edges for reading outdoors", () => {
  const dark = mobile.slice(mobile.indexOf("@media not (prefers-color-scheme: light)"));
  expect(dark).toMatch(/--text-2: #d2cdc5/);
  expect(dark).toMatch(/--island-ring: 0 0 0 1px rgba\(255, 245, 230, 0\.22\)/);
});

it("names the way to the Computer screen in words, not an icon alone", () => {
  expect(read("Home.svelte")).toMatch(/<Icon name="monitor" \/>Computer<\/a>/);
});
