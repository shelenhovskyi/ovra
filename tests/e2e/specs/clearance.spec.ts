import { crowdedControls } from "../clearance";
import { expect, test } from "../test";

// The measure behind `just ux tests/e2e/ux/clearance.ts`, on a page of its
// own: the git panel's Upload button 4 px under the side header's line
// (owner's Mac build, 2026-12-08) is found; at --sp-2 it is not.
const page = (gap: number) => `<!doctype html><body style="margin:0;font:14px sans-serif">
  <aside style="width:320px;background:#fff">
    <header style="padding:12px 16px;border-bottom:1px solid rgba(40,30,10,.11)">Git</header>
    <div style="padding:${gap}px 16px 16px;display:flex;justify-content:space-between;align-items:center">
      <span>main</span>
      <button style="height:34px;padding:0 16px;border:0;border-radius:6px;background:#2f45c5;color:#fff">Upload 1</button>
    </div>
    <div role="separator" style="height:8px"></div>
  </aside></body>`;

test("a filled button 4 px under a divider is crowded, 8 px is not", async ({ page: tab }) => {
  await tab.setContent(page(4));
  const found = await tab.evaluate(crowdedControls, null);
  expect(found.map((c) => `${c.side} ${c.gap}`)).toEqual(["top 4"]);
  await tab.setContent(page(8));
  expect(await tab.evaluate(crowdedControls, null)).toEqual([]);
});

// The commit box on the owner's Mac (2026-12-08): a field with its own square
// edge against the left end of the capsule that holds it and Commit, lower
// than the button.
const capsule = (
  fixed: boolean,
) => `<!doctype html><body style="margin:0;padding:16px;background:#fff;font:14px sans-serif">
  <div style="display:flex;align-items:flex-end;gap:4px;padding:${fixed ? "4px" : "4px 4px 4px 0"};background:#eee;border:1px solid #ccc;border-radius:18px;width:300px">
    <textarea rows="1" style="flex:1;box-sizing:border-box;height:28px;padding:4px 12px;line-height:20px;border:0;resize:none;background:transparent;${fixed ? "" : "box-shadow:inset 0 0 0 1px #888;height:24px"}"></textarea>
    <button style="height:28px;padding:0 12px;border:1px solid #bbb;border-radius:6px;background:#f6f6f6">Commit</button>
  </div></body>`;

test("a field's own edge against its capsule, out of line with its button, is crowded", async ({ page: tab }) => {
  await tab.setContent(capsule(false));
  const found = await tab.evaluate(crowdedControls, null);
  expect(
    found
      .filter((c) => c.what.startsWith("textarea"))
      .map((c) => c.side)
      .sort(),
  ).toEqual(["left", "middle"]);
  await tab.setContent(capsule(true));
  expect(await tab.evaluate(crowdedControls, null)).toEqual([]);
});
