import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import type { SessionInfo } from "../lib/protocol";
import LiveLine from "./LiveLine.svelte";

let app: Record<string, unknown> | null = null;

afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.replaceChildren();
});

it("says a quiet agent in one line, with Stop and Send a hint beside it", () => {
  const session = {
    id: "s1",
    project: "p1",
    status: { state: "working" },
    stuck: { kind: "silent", minutes: 10 },
  } as unknown as SessionInfo;
  const onstuckstop = vi.fn();
  const onhint = vi.fn();
  app = mount(LiveLine, {
    target: document.body,
    props: { session, messages: [], writing: false, root: null, disabled: false, onstuckstop, onhint },
  });
  flushSync();
  const line = document.querySelector("[data-testid=task-stuck]");
  expect(line?.querySelector(".why")?.textContent).toBe("No progress for 10 min");
  const buttons = [...(line?.querySelectorAll("button") ?? [])];
  expect(buttons.map((b) => b.textContent?.trim())).toEqual(["Stop", "Send a hint"]);
  buttons[0]?.click();
  buttons[1]?.click();
  expect(onstuckstop).toHaveBeenCalledOnce();
  expect(onhint).toHaveBeenCalledOnce();
});
