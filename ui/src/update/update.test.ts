import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { CoreEvent, Request, UpdateState } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import TestHost from "./TestHost.svelte";

let cleanup: (() => void)[] = [];

afterEach(() => {
  for (const off of cleanup) off();
  cleanup = [];
});

const BASE: UpdateState = { available: true, channel: "stable", version: "0.2.0" };

/** The host over a fake core that answers every `update.*` with `answer(request)`. */
function show(answer: (request: Request) => UpdateState) {
  const calls: Request[] = [];
  let emit: (event: CoreEvent) => void = () => {};
  const transport = {
    call: (request: Request) => {
      calls.push(request);
      return Promise.resolve({ type: "update.state", data: answer(request) });
    },
    onEvent: (listener: (event: CoreEvent) => void) => {
      emit = listener;
      return () => {};
    },
  } as unknown as Transport;
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport } });
  cleanup.push(() => {
    unmount(app);
    target.remove();
  });
  return { target, calls, emit: (event: CoreEvent) => emit(event) };
}

async function settle(): Promise<void> {
  flushSync();
  await new Promise((resolve) => setImmediate(resolve));
  flushSync();
}

const find = (target: HTMLElement, id: string) => target.querySelector<HTMLElement>(`[data-testid=${id}]`);

it("shows nothing in a build that does not update itself", async () => {
  const { target } = show(() => ({ ...BASE, available: false }));
  await settle();
  expect(target.textContent?.trim()).toBe("");
});

it("offers Restart to update once a build is ready, and waits while agents work", async () => {
  const ready = { version: "0.3.0", notes: "" };
  const { target, calls, emit } = show((r) =>
    r.method === "update.restart" ? { ...BASE, ready, waiting: true } : { ...BASE },
  );
  await settle();
  expect(find(target, "update-restart")).toBeNull();
  emit({ type: "update.changed", data: { ...BASE, ready } });
  await settle();
  find(target, "update-restart")?.click();
  await settle();
  expect(calls.at(-1)?.method).toBe("update.restart");
  const button = find(target, "update-restart") as HTMLButtonElement;
  expect(button.textContent).toBe("Updates when agents finish");
  expect(button.disabled).toBe(true);
});

it("says what is new once and marks it seen when closed", async () => {
  const fresh = { version: "0.2.0", notes: "- **Faster** lists" };
  const { target, calls } = show((r) => (r.method === "update.seen" ? { ...BASE } : { ...BASE, whats_new: fresh }));
  await settle();
  find(target, "update-whats-new")?.click();
  await settle();
  expect(find(target, "update-notes")?.innerHTML).toContain("<strong>Faster</strong>");
  find(target, "update-whats-new")?.click();
  await settle();
  expect(calls.at(-1)?.method).toBe("update.seen");
  expect(find(target, "update-whats-new")).toBeNull();
});

it("switches the channel and says why a look failed", async () => {
  const { target, calls } = show((r) =>
    r.method === "update.set_channel"
      ? { ...BASE, channel: "beta", problem: "Could not reach github.com" }
      : { ...BASE, checked_at_ms: Date.now() },
  );
  await settle();
  expect(find(target, "update-said")?.textContent).toContain("Up to date");
  const select = find(target, "update-channel") as HTMLSelectElement;
  select.value = "beta";
  select.dispatchEvent(new Event("change", { bubbles: true }));
  await settle();
  expect(calls.at(-1)).toEqual({ method: "update.set_channel", params: { channel: "beta" } });
  expect(find(target, "update-said")?.textContent).toBe("Could not reach github.com");
});
