import { describe, expect, it, vi } from "vitest";
import { handleOpenTerminalIn, openTerminalIn, openWaiting } from "./open-in";

describe("openTerminalIn", () => {
  it("keeps a request made before the panel mounts and hands it over once it does", () => {
    openTerminalIn("", { run: "ls" });
    expect(openWaiting()).toBe(true);
    const handler = vi.fn();
    const stop = handleOpenTerminalIn(handler);
    expect(handler).toHaveBeenCalledWith("", { run: "ls" });
    expect(openWaiting()).toBe(false);
    openTerminalIn("src");
    expect(handler).toHaveBeenLastCalledWith("src", undefined);
    expect(handler).toHaveBeenCalledTimes(2);
    stop();
  });
});
