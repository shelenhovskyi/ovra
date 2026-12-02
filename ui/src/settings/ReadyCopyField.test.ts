import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { ReadyCopy, Request } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import ReadyCopyField from "./ReadyCopyField.svelte";

let cleanup: (() => void)[] = [];

afterEach(() => {
  for (const off of cleanup) off();
  cleanup = [];
});

function show(ready: ReadyCopy, calls: Request[] = []): HTMLElement {
  const transport = {
    call: (request: Request) => {
      calls.push(request);
      const data =
        request.method === "orchestration.set_ready"
          ? { ...ready, on: request.params.on, state: "none", disk: undefined }
          : ready;
      return Promise.resolve({ type: "orchestration.ready", data });
    },
    onEvent: () => () => {},
  } as unknown as Transport;
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(ReadyCopyField, {
    target,
    props: { transport, project: "p1" },
  });
  cleanup.push(() => {
    unmount(app);
    target.remove();
  });
  return target;
}

async function settle(): Promise<void> {
  flushSync();
  await new Promise((resolve) => setImmediate(resolve));
  flushSync();
}

it("shows the switch only for projects with setup steps, with the copy's size once made", async () => {
  const none = show({ needed: false, on: true, state: "none" });
  await settle();
  expect(none.querySelector("[data-testid=ready-copy]")).toBeNull();

  const calls: Request[] = [];
  const made = show(
    {
      needed: true,
      on: true,
      state: "ready",
      disk: { bytes: 1_288_490_189, complete: true },
    },
    calls,
  );
  await settle();
  const toggle = made.querySelector<HTMLInputElement>("[data-testid=ready-copy]");
  expect(toggle?.checked).toBe(true);
  expect(made.querySelector("[data-testid=ready-copy-hint]")?.textContent).toContain("Uses up to 1.2 GB on disk.");

  toggle?.click();
  await settle();
  expect(calls.at(-1)).toEqual({
    method: "orchestration.set_ready",
    params: { project: "p1", on: false },
  });
  expect(toggle?.checked).toBe(false);
  expect(made.querySelector("[data-testid=ready-copy-hint]")?.textContent).toBe("The next task starts in it, set up.");
});
