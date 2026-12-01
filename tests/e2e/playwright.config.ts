import { defineConfig } from "@playwright/test";

// Runs against headless mode: `ovra-daemon` serves the built UI and the core.
// Build first: `just build-headless` (done by `just e2e`).
export default defineConfig({
  testDir: "./specs",
  // Each worker starts its own daemon (the `daemon` fixture in test.ts); each
  // page is its own client, and the core watches every project a client
  // holds, so parallel tests do not steal each other's fs.changed events.
  fullyParallel: true,
  // One worker: the e2e budget (scripts/test-budgets.json) sums test wall
  // times, and with two workers on a 4-core machine the tests slow each
  // other down by a fifth, by how much depends on the machine (the same
  // main read 74 s in one container and 79-86 s in others). On one worker
  // the sum is the work the tests do. `--workers 2` still works for a
  // quicker look; its sum is not the budget's.
  workers: 1,
  // Hard limits; budgets are in scripts/test-budgets.json.
  timeout: 10_000,
  globalTimeout: 120_000,
  reporter: [process.env.CI ? ["github"] : ["list"], ["json", { outputFile: "test-results/report.json" }]],
  use: {
    trace: "off",
    // Every action waits for the element to hold still over two animation
    // frames. Headless Chromium draws at most 60 frames a second, so that
    // wait alone was 20-30 ms of each click; without the cap a frame comes
    // as soon as it is drawn. Reduced motion stops the endless spinners,
    // which would otherwise redraw as fast as they can. About a tenth of the
    // suite's time on one worker.
    reducedMotion: "reduce",
    launchOptions: { args: ["--disable-frame-rate-limit", "--disable-gpu-vsync"] },
  },
});
