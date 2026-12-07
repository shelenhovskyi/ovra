// The phone's look as rules: jsdom does not lay out, so these read the CSS.
import { readFileSync } from "node:fs";
import { expect, it } from "vitest";

const read = (file: string) => readFileSync(`${import.meta.dirname}/${file}`, "utf8");
const mobile = read("mobile.css");
const task = read("Task.svelte");
const screen = read("Screen.svelte");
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
    ["Compose.svelte", read("Compose.svelte")],
    ["Header.svelte", read("Header.svelte")],
    ["TabBar.svelte", read("TabBar.svelte")],
    ["Tasks.svelte", read("Tasks.svelte")],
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

it("keeps the bar on top and the reply box at the foot, with only the conversation scrolling", () => {
  // The page never scrolls; each screen scrolls its body between the two.
  expect(rule(mobile, "html,\nbody")).toContain("overflow: hidden");
  expect(rule(screen, ".top")).toContain("flex: none");
  expect(rule(screen, ".body")).toContain("overflow-y: auto");
  expect(rule(screen, ".foot")).toContain("flex: none");
  // The app is as tall as what the keyboard leaves, so the box rises with it.
  expect(rule(read("App.svelte"), "main")).toContain("height: var(--vvh, 100dvh)");
});

it("tints your own messages in ink on the phone's desk", () => {
  expect(rule(task, ".you")).toContain("background: color-mix(in srgb, var(--accent) 14%, var(--s1))");
});

it("in the dark theme brightens secondary text and sheet edges for reading outdoors", () => {
  const dark = mobile.slice(mobile.indexOf(`html:root[data-scheme="dark"]`));
  expect(dark).toMatch(/--text-2: #d2cdc5/);
  expect(dark).toMatch(/--island-ring: 0 0 0 1px rgba\(255, 245, 230, 0\.22\)/);
});

it("names every place in the tab bar in words, not an icon alone", () => {
  const bar = read("TabBar.svelte");
  for (const label of ["Needs you", "Tasks", "Coordinator", "Computer"]) expect(bar).toContain(`label: "${label}"`);
  expect(bar).toMatch(/<span>\{label\}<\/span>/);
});

it("draws radios and switches itself, so iOS shows no black disc for an unchosen one", () => {
  expect(rule(mobile, ':where(input[type="radio"], input[role="switch"])')).toContain("appearance: none");
  expect(rule(mobile, ':where(input[type="radio"]:checked)')).toContain("var(--accent)");
  expect(rule(mobile, ':where(input[type="radio"], input[role="switch"]):focus-visible')).toContain("outline:");
});
