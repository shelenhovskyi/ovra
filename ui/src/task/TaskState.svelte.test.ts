import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { announced } from "../kit/announce.svelte";
import type { HeaderInput } from "./header";
import TaskState from "./TaskState.svelte";

let app: Record<string, unknown> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.replaceChildren();
});

it("says the open task turning Failed once, and not the word it opened with", () => {
  const info = $state<Omit<HeaderInput, "now">>({
    status: { state: "working" },
    statusSince: undefined,
    review: null,
    approval: null,
    question: null,
    failed: false,
  });
  const before = announced.count;
  app = mount(TaskState, { target: document.body, props: { info } });
  flushSync();
  expect(announced.count).toBe(before);
  info.status = { state: "failed", message: "x" };
  flushSync();
  expect([announced.text, announced.count]).toEqual(["Failed.", before + 1]);
  flushSync();
  expect(announced.count).toBe(before + 1);
});
