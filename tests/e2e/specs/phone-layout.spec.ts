import type { Locator, Page } from "@playwright/test";
import { pairedPhone } from "../phone-paired";
import { expect, test } from "../test";

// The phone app's layout on the smallest common iPhone, with canned answers
// from the computer (no daemon state, so it runs beside any other test).
// Every screen: nothing wider than the screen (a wide table or code line
// scrolls in its own box), the last block clear of the tab bar or reply box,
// and each group's small title the same distance above its card and in line
// with the card's rows.
test.use({ viewport: { width: 375, height: 667 }, hasTouch: true, isMobile: true });

type Layout = { wide: string[]; endRoom: number; titleGaps: number[]; titleInsets: number[] };

/** Measures the open screen with its body scrolled to the end. */
function measure(): Layout {
  const body = document.querySelector<HTMLElement>("[data-testid=screen-body]");
  if (!body) throw new Error("no screen body");
  const wide: string[] = [];
  for (const el of [document.documentElement, document.body, body])
    if (el.scrollWidth > el.clientWidth)
      wide.push(`${el.dataset.testid ?? el.localName} ${el.scrollWidth} > ${el.clientWidth}`);
  // Anything drawn past the screen's right edge, though a box around it clips it.
  for (const el of body.querySelectorAll<HTMLElement>("*")) {
    if (el.closest(".md-table, pre")) continue;
    const r = el.getBoundingClientRect();
    if (r.width > 0 && r.right > innerWidth + 0.5)
      wide.push(`${el.localName}.${el.className} right ${Math.round(r.right)}`);
  }
  body.scrollTop = body.scrollHeight;
  const inner = body.firstElementChild as HTMLElement;
  const last = inner.lastElementChild;
  if (!last) throw new Error(`${location.hash}: empty screen`);
  const endRoom = body.getBoundingClientRect().bottom - last.getBoundingClientRect().bottom;
  const titleGaps: number[] = [];
  const titleInsets: number[] = [];
  for (const title of body.querySelectorAll<HTMLElement>(".group-title")) {
    const next = title.nextElementSibling as HTMLElement;
    const t = title.getBoundingClientRect();
    const n = next.getBoundingClientRect();
    titleGaps.push(Math.round(n.top - t.bottom));
    // The title's words start where the card's rows do.
    titleInsets.push(Math.round(t.left + parseFloat(getComputedStyle(title).paddingLeft) - n.left));
  }
  return { wide, endRoom, titleGaps, titleInsets };
}

test("phone screens fit the screen, keep clear of the bars and space groups alike", { tag: "@look" }, async ({
  page,
}) => {
  await pairedPhone(page);
  // Each screen is measured once what it loads is on it.
  const screens: [string, (page: Page) => Locator][] = [
    ["#/", (p) => p.getByRole("button", { name: "Allow" })],
    ["#/tasks", (p) => p.getByRole("link", { name: /Add dark mode to settings/ })],
    ["#/coordinator", (p) => p.locator(".md-table")],
    ["#/computer", (p) => p.getByTestId("capacity")],
    ["#/task/c1", (p) => p.locator(".md-table")],
    ["#/task/s2", (p) => p.getByRole("heading", { name: "What it did" })],
  ];
  for (const [hash, ready] of screens) {
    await page.evaluate((h) => {
      location.hash = h;
    }, hash);
    await expect(ready(page).first()).toBeVisible();
    const layout = await page.evaluate(measure);
    expect(layout.wide, hash).toEqual([]);
    expect(layout.endRoom, hash).toBeGreaterThanOrEqual(16);
    for (const gap of layout.titleGaps) expect(gap, hash).toBe(8);
    for (const inset of layout.titleInsets) expect(inset, hash).toBe(16);
    // The wide table scrolls inside its own box.
    if (hash === "#/task/c1" || hash === "#/coordinator")
      expect(await page.locator(".md-table").evaluate((el) => el.scrollWidth > el.clientWidth)).toBe(true);
  }
});
