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

// jsdom's window is 1024 px wide, which Ovra treats as a narrow window
// (side/changes-width.ts). Tests draw the default window instead, as wide as
// the e2e tests' (1280 px); a test of the narrow window sets its own width.
if (typeof window !== "undefined")
  Object.defineProperty(window, "innerWidth", { configurable: true, writable: true, value: 1280 });

// Test files share one window (`isolate: false`): each starts with an empty
// localStorage, so what one file's components remembered (sessions closed in
// a project, say) does not change another's.
if (typeof localStorage !== "undefined") localStorage.clear();
