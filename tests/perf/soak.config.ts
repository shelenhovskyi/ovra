import { defineConfig } from "@playwright/test";

// The soak (`just soak`): many fake agent sessions against the headless
// build with the scripted fake agent, then the window at rest. Outside the
// gate and CI's speed job; targets are in targets.json under soak.*.
export default defineConfig({
  testDir: "./soak",
  globalSetup: "./soak-setup.ts",
  globalTeardown: "./soak-teardown.ts",
  workers: 1,
  timeout: 300_000,
  reporter: [["list"]],
  use: { trace: "off", viewport: { width: 1280, height: 800 } },
});
