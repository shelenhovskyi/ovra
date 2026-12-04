import { flushSync, mount, unmount } from "svelte";
import { expect, it } from "vitest";
import type { KeepAwakeMode, Request } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import TestHost from "./TestHost.svelte";

async function show(mode: KeepAwakeMode): Promise<{ target: HTMLElement; done: () => void }> {
  const transport = {
    call: ((request: Request) =>
      request.method === "power.get"
        ? Promise.resolve({ type: "power.state", data: { mode, awake: mode !== "off" } })
        : Promise.reject(new Error(`unexpected ${request.method}`))) as Transport["call"],
    onEvent: () => () => {},
  } as Transport;
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport } });
  flushSync();
  await new Promise((resolve) => setImmediate(resolve));
  flushSync();
  return {
    target,
    done: () => {
      unmount(app);
      target.remove();
    },
  };
}

it("says nothing under Off, the default, and what the other modes do", async () => {
  const off = await show("off");
  expect(off.target.querySelector("[data-testid=keep-awake-field]")).not.toBeNull();
  expect(off.target.querySelector("[data-testid=keep-awake-state]")).toBeNull();
  off.done();

  const on = await show("while_agents_work");
  expect(on.target.querySelector("[data-testid=keep-awake-state]")?.textContent?.trim()).toBe(
    "Keeping the computer awake. The display may still turn off.",
  );
  on.done();
});
