import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { AttachmentUsage, Request } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import AttachmentsField from "./AttachmentsField.svelte";

let cleanup: (() => void)[] = [];

afterEach(() => {
  for (const off of cleanup) off();
  cleanup = [];
});

function show(usage: AttachmentUsage, after: AttachmentUsage, calls: Request[]): HTMLElement {
  const transport = {
    call: (request: Request) => {
      calls.push(request);
      const data = request.method === "context.clean_up" ? after : usage;
      return Promise.resolve({ type: "context.usage", data });
    },
    onEvent: () => () => {},
  } as unknown as Transport;
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(AttachmentsField, { target, props: { transport, project: "p1" } });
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

it("says what the attachments take and cleans up the ones no message used today", async () => {
  const calls: Request[] = [];
  const target = show(
    { files: 3, bytes: 3 * 1024 ** 2, removable: 2 },
    { files: 1, bytes: 1024 ** 2, removable: 0 },
    calls,
  );
  await settle();
  const line = () => target.querySelector("[data-testid=attachments-disk]")?.textContent ?? "";
  expect(line()).toContain("Attachments use 3");
  target.querySelector<HTMLButtonElement>("button")?.click();
  await settle();
  expect(calls.map((c) => c.method)).toEqual(["context.usage", "context.clean_up"]);
  expect(target.querySelector("button")).toBeNull();
  expect(line()).toContain("Attachments use 1");
});

it("shows nothing without attachments", async () => {
  const target = show({ files: 0, bytes: 0, removable: 0 }, { files: 0, bytes: 0, removable: 0 }, []);
  await settle();
  expect(target.querySelector("[data-testid=attachments-disk]")).toBeNull();
});
