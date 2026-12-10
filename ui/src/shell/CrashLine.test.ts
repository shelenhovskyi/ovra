import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { CrashState } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import CrashLine from "./CrashLine.svelte";

let cleanup: (() => void) | null = null;
afterEach(() => {
  cleanup?.();
  cleanup = null;
  document.body.innerHTML = "";
});

function setup(crash: CrashState) {
  const calls: string[] = [];
  const transport = {
    call: async (request: { method: string }) => {
      calls.push(request.method);
      return request.method === "info.crash" ? { type: "info.crash", data: crash } : { type: "ok" };
    },
  } as unknown as Pick<Transport, "call">;
  const app = mount(CrashLine, { target: document.body, props: { transport } });
  cleanup = () => unmount(app);
  flushSync();
  return calls;
}

const line = () => document.querySelector<HTMLElement>("[data-testid=crash-line]");

describe("CrashLine", () => {
  it("shows nothing after a run that quit", async () => {
    const calls = setup({ safe_start: false });
    await vi.waitFor(() => expect(calls).toEqual(["info.crash"]));
    flushSync();
    expect(line()).toBeNull();
  });

  it("copies the report and stays closed once closed", async () => {
    const writeText = vi.fn(async () => {});
    vi.stubGlobal("navigator", { clipboard: { writeText } });
    const calls = setup({ report: { at_ms: 1, text: "panicked at x" }, safe_start: false });
    await vi.waitFor(() => expect(line()?.textContent).toContain("Ovra quit unexpectedly."));
    const copy = line()?.querySelector<HTMLButtonElement>("[data-testid=crash-copy]");
    copy?.click();
    await vi.waitFor(() => expect(copy?.textContent).toBe("Copied"));
    expect(writeText).toHaveBeenCalledWith("panicked at x");
    line()?.querySelector<HTMLButtonElement>("[aria-label=Close]")?.click();
    flushSync();
    expect(line()).toBeNull();
    expect(calls).toContain("info.dismiss_crash");
    vi.unstubAllGlobals();
  });

  it("keeps Copy report when the clipboard refuses", async () => {
    const writeText = vi.fn(async () => {
      throw new Error("no focus");
    });
    vi.stubGlobal("navigator", { clipboard: { writeText } });
    setup({ report: { at_ms: 1, text: "panicked" }, safe_start: false });
    await vi.waitFor(() => expect(line()).not.toBeNull());
    const copy = line()?.querySelector<HTMLButtonElement>("[data-testid=crash-copy]");
    copy?.click();
    await vi.waitFor(() => expect(writeText).toHaveBeenCalled());
    await Promise.resolve();
    flushSync();
    expect(copy?.textContent).toBe("Copy report");
    vi.unstubAllGlobals();
  });

  it("says a safe start left extensions and tabs out", async () => {
    setup({ safe_start: true });
    await vi.waitFor(() => expect(line()?.textContent).toContain("without extensions and tabs"));
    expect(line()?.querySelector("[data-testid=crash-copy]")).toBeNull();
  });
});
