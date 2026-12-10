import { expect, it } from "vitest";
import type { CoreEvent, Request } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import { Dictation, placed } from "./dictation.svelte";

function fake(listen: () => Promise<unknown> = () => Promise.resolve({ type: "ok" })) {
  const calls: string[] = [];
  let send: (event: CoreEvent) => void = () => {};
  const transport = {
    call: (request: Request) => {
      calls.push(request.method);
      if (request.method === "ondevice.get") {
        return Promise.resolve({
          type: "ondevice.state",
          data: { dictation: true, model: false, names: true },
        });
      }
      if (request.method === "ondevice.listen") return listen();
      return Promise.resolve({ type: "ok" });
    },
    onEvent: (listener: (event: CoreEvent) => void) => {
      send = listener;
      return () => {};
    },
  } as unknown as Transport;
  return { transport, calls, send: (event: CoreEvent) => send(event) };
}

async function tick(): Promise<void> {
  for (let i = 0; i < 3; i++) await Promise.resolve();
}

it("puts heard words where the caret was, a space apart from the text around them", () => {
  expect(placed("", "Fix it", "")).toBe("Fix it");
  expect(placed("Please", "fix it", "")).toBe("Please fix it");
  expect(placed("Please ", "fix it", "now")).toBe("Please fix it now");
  expect(placed("a", "", "b")).toBe("ab");
});

it("listens for one box, passes on what it hears and ends when the core says", async () => {
  const { transport, calls, send } = fake();
  const dictation = new Dictation(transport);
  await tick();
  expect(dictation.can).toBe(true);
  const heard: string[] = [];
  await dictation.toggle("task-s1", (text) => heard.push(text));
  expect(dictation.listening).toBe("task-s1");
  send({ type: "ondevice.heard", data: { text: "Fix" } });
  send({ type: "ondevice.heard", data: { text: "Fix the export" } });
  // A second press stops it; the last words still come.
  await dictation.toggle("task-s1", () => {});
  send({ type: "ondevice.heard", data: { text: "Fix the export button" } });
  send({ type: "ondevice.stopped", data: {} });
  expect(heard).toEqual(["Fix", "Fix the export", "Fix the export button"]);
  expect(dictation.listening).toBe(null);
  expect(calls).toEqual(["ondevice.get", "ondevice.listen", "ondevice.stop"]);
});

it("says why it could not listen", async () => {
  const refused = () =>
    Promise.reject(
      new CoreError({
        code: "unavailable",
        message: "Ovra may not use the microphone",
      }),
    );
  const { transport, send } = fake(refused);
  const dictation = new Dictation(transport);
  await dictation.toggle("coordinator-box", () => {});
  expect(dictation.listening).toBe(null);
  expect(dictation.problem).toBe("Ovra may not use the microphone");
  send({ type: "ondevice.stopped", data: { problem: "late" } });
  expect(dictation.problem).toBe("Ovra may not use the microphone");
});
