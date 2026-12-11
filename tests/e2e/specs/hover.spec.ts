import { silentOnHover } from "../hover";
import { expect, test } from "../test";

// The measure behind `just ux tests/e2e/ux/hover.ts`, on a page of its own: a
// row whose hover fill is one shade off its ground (the done rows of the
// owner's Mac build, 2026-12-08) and a button that keeps the arrow are found;
// a row with a fill that shows and the hand is not.
const page = `<!doctype html><body style="margin:0;font:14px sans-serif;background:#1b1a18;color:#edebe7">
  <style>
    .row { display:block; width:240px; height:28px; border:0; color:inherit; background:transparent; cursor:pointer }
    .faint:hover { background:#1d1c1a }
    .seen:hover { background:#2b2a27 }
    .stop { height:28px; padding:0 12px; border:0; color:inherit; background:#2a2926; cursor:default }
    .stop:hover { background:#34322f }
  </style>
  <button class="row faint">Done task</button>
  <button class="row seen">Open task</button>
  <button class="stop">Stop</button>
  <button class="row faint" disabled>Off</button>
</body>`;

test("a hover one shade off the ground and an arrow on a button are found", async ({ page: tab }) => {
  await tab.setContent(page);
  const found = await silentOnHover(tab, { away: { x: 600, y: 400 } });
  expect(found.map((f) => `${f.why} ${f.what}`)).toEqual([
    'no-change button.row.faint "Done task"',
    'cursor button.stop "Stop"',
  ]);
});

// The answer bubble of the owner's build (2026-12-11): its Change button lay hidden out of the flow and
// came into it under the pointer, so the bubble grew and what was under it jumped. A row whose hover is a
// fill, and a bubble whose button shows in room kept for it, stay where they are.
const jumps = `<!doctype html><body style="margin:0;font:14px sans-serif;background:#1b1a18;color:#edebe7">
  <style>
    .said { position:relative; width:240px; padding:8px; background:#2b2a27 }
    .said:not(:hover) .change { position:absolute; top:0; left:0; opacity:0 }
    .kept { width:240px; padding:8px; background:#2b2a27 }
    .kept:not(:hover) .change { visibility:hidden }
    .change { height:24px; cursor:pointer }
    .row { display:block; width:240px; height:28px; border:0; color:inherit; background:transparent; cursor:pointer }
    .row:hover { background:#3b3a37 }
  </style>
  <div class="said"><p style="margin:0">Which one?</p><p style="margin:0">Web</p><button class="change">Change</button></div>
  <p>Next line</p>
  <div class="kept"><p style="margin:0">Which one?</p><button class="change">Change</button></div>
  <button class="row">Open task</button>
</body>`;

test("a bubble that grows a button under the pointer is found; a fill and kept room are not", async ({ page: tab }) => {
  await tab.setContent(jumps);
  const found = await silentOnHover(tab, { away: { x: 600, y: 400 } });
  expect(found.filter((f) => f.why === "shift").map((f) => f.what)).toEqual(['div.said "Which one?WebChange"']);
});
