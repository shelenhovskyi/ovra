import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { Copies, Request } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import CopiesDiskField from "./CopiesDiskField.svelte";

let cleanup: (() => void)[] = [];

afterEach(() => {
  for (const off of cleanup) off();
  cleanup = [];
});

function show(copies: Copies, after: Copies, calls: Request[]): HTMLElement {
  const transport = {
    call: (request: Request) => {
      calls.push(request);
      const data = request.method === "orchestration.clean_up" ? after : copies;
      return Promise.resolve({ type: "orchestration.copies", data });
    },
    onEvent: () => () => {},
  } as unknown as Transport;
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(CopiesDiskField, { target, props: { transport, project: "p1" } });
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

it("says what the copies take and cleans up the stopped tasks' copies", async () => {
  const calls: Request[] = [];
  const gb = 5 * 1024 ** 3;
  const target = show(
    { disk: { bytes: gb, complete: true }, stopped: 2 },
    { disk: { bytes: gb / 5, complete: true }, stopped: 0 },
    calls,
  );
  await settle();
  const line = () => target.querySelector("[data-testid=copies-disk]")?.textContent ?? "";
  expect(line()).toContain("Task copies use up to");
  const button = target.querySelector<HTMLButtonElement>("button");
  button?.click();
  await settle();
  expect(calls.map((c) => c.method)).toEqual(["orchestration.copies", "orchestration.clean_up"]);
  // Nothing left to clean up: the button goes, the size stays.
  expect(target.querySelector("button")).toBeNull();
  expect(line()).toContain("Task copies use up to");
});

it("shows nothing without copies", async () => {
  const target = show({ disk: { bytes: 0, complete: true }, stopped: 0 }, { disk: null, stopped: 0 }, []);
  await settle();
  expect(target.querySelector("[data-testid=copies-disk]")).toBeNull();
});

it("says which stopped tasks keep their copies after Clean up, as their work waits", async () => {
  const gb = 1024 ** 3;
  const target = show(
    { disk: { bytes: gb, complete: true }, stopped: 2 },
    { disk: { bytes: gb, complete: true }, stopped: 1 },
    [],
  );
  await settle();
  target.querySelector<HTMLButtonElement>("button")?.click();
  await settle();
  expect(target.querySelector("[data-testid=copies-waiting]")?.textContent).toContain("1 stopped task keeps its copy");
  expect(target.querySelector("button")).toBeNull();
});
