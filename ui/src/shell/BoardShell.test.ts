import { flushSync, mount, unmount } from "svelte";
import { describe, expect, it } from "vitest";
import { listCommands } from "../keys/commands";
import type { Request } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import BoardShell from "./BoardShell.svelte";

/** A transport that answers info.get and nothing else. */
function fakeTransport(): Transport {
  return {
    call: ((request: Request) =>
      request.method === "info.get"
        ? Promise.resolve({ type: "info", data: { name: "ovra", version: "0.0.0", mode: "test" } })
        : Promise.reject(new Error(`unexpected ${request.method}`))) as Transport["call"],
    onEvent: () => () => {},
  };
}

describe("BoardShell", () => {
  it("draws the top bar and the board, and offers the way back to the classic window", () => {
    const target = document.createElement("div");
    const app = mount(BoardShell, { target, props: { transport: fakeTransport() } });
    flushSync();
    expect(target.querySelector("[data-testid=top-bar]")).not.toBeNull();
    expect(target.querySelector("main[aria-label=Board]")).not.toBeNull();
    expect(listCommands().find((c) => c.id === "view.switch_window")?.title).toBe("Use the classic window");
    unmount(app);
    expect(listCommands().find((c) => c.id === "view.switch_window")).toBeUndefined();
  });
});
