import { defineConfig } from "@playwright/test";

// Runs against headless mode: `ovra-daemon` serves the built UI and the core.
// Build first: `just build-headless` (done by `just e2e`).
//
// Chromium by default. OVRA_E2E_BROWSER=webkit (`just e2e-webkit`) runs the
// same specs in WebKit, the engine of the macOS app's window, so a WebKit
// bug starts as a failing test rather than on the owner's Mac.
const webkit = process.env.OVRA_E2E_BROWSER === "webkit";
export default defineConfig({
  testDir: "./specs",
  // Each worker starts its own daemon (the `daemon` fixture in test.ts); each
  // page is its own client, and the core watches every project a client
  // holds, so parallel tests do not steal each other's fs.changed events.
  fullyParallel: true,
  // Workers as Playwright picks them (half the cores). The e2e budget is
  // counted on one worker by `just e2e-budget` (scripts/test-budgets.json).
  // Hard limits; budgets are in scripts/test-budgets.json.
  // WebKit runs every step ~1.6x slower than Chromium; its limit scales
  // with it (coordinator, 2026-12-11). Chromium's 10 s still catches a
  // slow test; the budgets in scripts/test-budgets.json are unchanged.
  timeout: webkit ? 15_000 : 10_000,
  globalTimeout: 180_000,
  // An assertion that fails polls again after 20, 50, 100, 100 ms, then
  // every 500 ms, but leaves out any step over a fifth of its timeout: under
  // 2.5 s it polls every 100 ms. Things that take 0.3-0.8 s (a review list,
  // a git status) were each caught up to half a second late, about a seventh
  // of the parallel run. Slower steps pass their own timeout.
  expect: { timeout: 2_400 },
  reporter: [
    process.env.CI ? ["github"] : ["list"],
    ["json", { outputFile: webkit ? "test-results/report-webkit.json" : "test-results/report.json" }],
  ],
  use: {
    trace: "off",
    // A worker's tests share one browser context and page, reset between
    // tests (test.ts says what else is reset): the page's renderer keeps
    // the UI's compiled code, so a page start takes ~0.16 s instead of
    // ~0.25 s, a tenth of the suite on one worker.
    reuseContext: true,
    // Every action waits for the element to hold still over two animation
    // frames. Headless Chromium draws at most 60 frames a second, so that
    // wait alone was 20-30 ms of each click; without the cap a frame comes
    // as soon as it is drawn. Reduced motion stops the endless spinners,
    // which would otherwise redraw as fast as they can. About a tenth of the
    // suite's time on one worker.
    reducedMotion: "reduce",
    // The phone page's service worker would answer its fetches itself;
    // WebKit then never shows them to page.route, so the specs' stubs
    // would be passed by. No spec tests the worker.
    serviceWorkers: "block",
    browserName: webkit ? "webkit" : "chromium",
    // Chromium's own flags.
    launchOptions: webkit ? {} : { args: ["--disable-frame-rate-limit", "--disable-gpu-vsync"] },
  },
});
