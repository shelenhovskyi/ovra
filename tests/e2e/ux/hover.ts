// Finds every clickable thing that does not answer the pointer, screen by screen:
//
//   just ux tests/e2e/ux/hover.ts
//
// Every button, link, row, tab, menu item and chip shows the hand and looks
// different under the pointer (tests/e2e/hover.ts). The owner's Mac build
// showed done task rows that changed only the cursor and a Stop button that
// kept the arrow (2026-12-08). Nothing moves under the pointer either: an
// answer's bubble that grew a button on hover made the conversation jump
// (2026-12-11). It walks the screens of overflow.ts (every
// menu, popover, the task, each side tab, the approval box, every Settings
// page, the project's Preview with its Run in choice) in dark and light; a thing measured on one screen is not measured
// again in the same theme. Findings go to <out>/findings.json, screenshots
// beside them. Not part of `just e2e` or its budget. OVRA_UX_SIZES=1100x700
// changes the window size (default 1280x800).

import { silentOnHover } from "../hover.ts";
import { report } from "./harsh-kit.ts";
import { walkScreens } from "./overflow.ts";
import type { Session } from "./run.ts";

const SIZES = (process.env.OVRA_UX_SIZES ?? "1280x800").split(",").map((s) => {
  const [width, height] = s.split("x").map(Number);
  return { width: width ?? 0, height: height ?? 0 };
});

export default async function hover(session: Session): Promise<void> {
  const seen = new Map<string, Set<string>>();
  const { out, found } = await walkScreens(session, SIZES, async (page, screen) => {
    const theme = screen.includes("-light-") ? "light" : "dark";
    const mine = seen.get(theme) ?? new Set<string>();
    seen.set(theme, mine);
    const size = page.viewportSize() ?? { width: 1280, height: 800 };
    const silent = await silentOnHover(page, { seen: mine, away: { x: size.width - 2, y: size.height - 2 } });
    return silent.map((s) => ({
      screen,
      check: `hover-${s.why === "no-change" ? "silent" : s.why}`,
      what:
        s.why === "cursor" ? `${s.what} cursor ${s.cursor}` : s.why === "shift" ? `${s.what} moved ${s.moved}` : s.what,
    }));
  });
  report(session, out, found);
}
