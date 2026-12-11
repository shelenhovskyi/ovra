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

it("says why each task's copy stayed after Clean up, in the core's words", async () => {
  const gb = 1024 ** 3;
  const target = show(
    { disk: { bytes: gb, complete: true }, stopped: 2 },
    {
      disk: { bytes: gb, complete: true },
      stopped: 1,
      kept: [
        { task: "t1", coordinator: "s1", why: { kind: "server" } },
        { task: "t2", coordinator: "s2", why: { kind: "git", reason: "it holds .env" } },
      ],
    },
    [],
  );
  await settle();
  target.querySelector<HTMLButtonElement>("button")?.click();
  await settle();
  const rows = [...target.querySelectorAll("[data-testid=copies-kept] li")].map((li) => li.textContent);
  expect(rows).toHaveLength(2);
  expect(rows[0]).toContain("a server still runs in it");
  expect(rows[1]).toContain("git keeps it: it holds .env");
  expect(target.querySelector("button")).toBeNull();
});
