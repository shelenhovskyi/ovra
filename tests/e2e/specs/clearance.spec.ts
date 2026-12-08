import { crowdedButtons } from "../clearance";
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
  const found = await tab.evaluate(crowdedButtons, null);
  expect(found.map((c) => `${c.side} ${c.gap}`)).toEqual(["top 4"]);
  await tab.setContent(page(8));
  expect(await tab.evaluate(crowdedButtons, null)).toEqual([]);
});
