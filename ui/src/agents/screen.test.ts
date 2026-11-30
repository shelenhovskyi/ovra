import { describe, expect, it } from "vitest";
import type { CoreEvent, Request } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { attachScreen, typeKeys } from "./screen";

function fake(tail: { data: string; seq: number }) {
  const listeners: ((event: CoreEvent) => void)[] = [];
  const calls: Request[] = [];
  let answer: (() => void) | null = null;
  const transport = {
    call: (request: Request) => {
      calls.push(request);
      if (request.method !== "agents.screen") return Promise.resolve({ type: "ok", data: null });
      return new Promise((resolve) => {
        answer = () => resolve({ type: "agents.screen", data: tail });
      });
    },
    onEvent: (listener: (event: CoreEvent) => void) => {
      listeners.push(listener);
      return () => listeners.splice(listeners.indexOf(listener), 1);
    },
  } as unknown as Transport;
  const emit = (session: string, data: string, seq: number) => {
    for (const l of [...listeners]) l({ type: "agents.screen", data: { session, data, seq } });
  };
  return { transport, calls, emit, answer: () => answer?.(), listeners };
}

describe("attachScreen", () => {
  it("draws the kept tail, then only newer output of its own session", async () => {
    const core = fake({ data: "> ", seq: 2 });
    const drawn: string[] = [];
    const stop = attachScreen(core.transport, "s1", {
      write: (data) => drawn.push(data),
      reset: () => drawn.push("<reset>"),
    });
    // Output while the tail loads: the tail has the first, not the second.
    core.emit("s1", "old", 2);
    core.emit("s1", "a", 3);
    core.emit("s2", "other", 4);
    core.answer();
    await Promise.resolve();
    await Promise.resolve();
    expect(drawn).toEqual(["<reset>", "> ", "a"]);
    core.emit("s1", "a", 3);
    core.emit("s1", "b", 4);
    expect(drawn).toEqual(["<reset>", "> ", "a", "b"]);
    stop();
    expect(core.listeners).toHaveLength(0);
  });

  it("passes keys to the session", () => {
    const core = fake({ data: "", seq: 0 });
    typeKeys(core.transport, "s1", "y\r");
    expect(core.calls).toEqual([{ method: "agents.screen_input", params: { session: "s1", data: "y\r" } }]);
  });
});
