// Vitest setup for every UI test file (see `test.setupFiles` in vite.config.ts).
import { vi } from "vitest";

// `vi.waitFor` polls every 50 ms by default, so a condition that is not met on
// the first check costs a whole 50 ms. Poll every millisecond instead; the
// timeout stays the same.
const waitFor = vi.waitFor;
vi.waitFor = ((callback, options) =>
  waitFor(
    callback,
    typeof options === "number" ? { timeout: options, interval: 1 } : { interval: 1, ...options },
  )) as typeof vi.waitFor;

// A first visit opens in Tasks (docs/specs/tasks-window.md); most tests are
// about Code with the Agents column beside it, as in the Playwright suite.
// Tests of Tasks switch to it; tests of Code without Agents hide it.
if (typeof localStorage !== "undefined") {
  localStorage.setItem("ovra.view", "code");
  localStorage.setItem("ovra.layout", '{"agentsInCode":true}');
}
