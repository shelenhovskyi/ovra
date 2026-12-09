// Finds every button with no air round it, screen by screen:
//
//   just ux tests/e2e/ux/clearance.ts
//
// A button that draws a fill or an outline keeps --sp-2 (8 px) from a divider,
// the drawn edge of the box it sits in and the next filled control
// (tests/e2e/clearance.ts). The owner's Mac build showed the git panel's
// "Upload 10" 4 px under the side header's line (2026-12-08). It walks the
// screens of overflow.ts (every menu, popover, the task, each side tab, the
// approval box, every Settings page, the project's Preview with its Run in
// choice) and the phone app's screens.
// Findings go to <out>/findings.json, screenshots beside them. Not part of
// `just e2e` or its budget. OVRA_UX_SIZES=1100x700 narrows the window sizes
// (default 1280x800 and 900x600).

import { crowdedControls } from "../clearance.ts";
import { pairedPhone } from "../phone-paired.ts";
import { type Finding, report } from "./harsh-kit.ts";
import { walkScreens } from "./overflow.ts";
import type { Session } from "./run.ts";

const SIZES = (process.env.OVRA_UX_SIZES ?? "1280x800,900x600").split(",").map((s) => {
  const [width, height] = s.split("x").map(Number);
  return { width: width ?? 0, height: height ?? 0 };
});

const PHONE = ["#/", "#/tasks", "#/coordinator", "#/computer", "#/task/c1", "#/task/s2"];

async function crowded(page: Session["page"], screen: string): Promise<Finding[]> {
  return (await page.evaluate(crowdedControls, null)).map((c) => ({
    screen,
    check: "crowded",
    what: `${c.what} ${c.gap}px ${c.side} of ${c.near}`,
  }));
}

export default async function clearance(session: Session): Promise<void> {
  const { out, found } = await walkScreens(session, SIZES, crowded);
  for (const scheme of ["dark", "light"] as const) {
    const context = await session.browser.newContext({
      viewport: { width: 375, height: 667 },
      hasTouch: true,
      isMobile: true,
      colorScheme: scheme,
    });
    const page = await context.newPage();
    try {
      await pairedPhone(page, session.url);
      for (const hash of PHONE) {
        await page.evaluate((h) => {
          location.hash = h;
        }, hash);
        await page.waitForTimeout(400);
        const name = `phone-${scheme}-${hash.replace(/[#/]+/g, "-").replace(/^-|-$/g, "") || "home"}`;
        await page.screenshot({ path: `${out}/${name}.png` });
        found.push(...(await crowded(page, name)));
      }
    } catch (err) {
      found.push({ screen: `phone-${scheme}`, check: "walk", what: String(err).split("\n")[0] ?? "" });
    }
    await context.close();
  }
  report(session, out, found);
}
