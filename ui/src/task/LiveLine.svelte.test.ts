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

it("counts only a step that began while the page was open, and not beside the stuck hint", async () => {
  vi.useFakeTimers();
  const call = (command: string) => ({ name: "Bash", call: { kind: "execute", command } });
  const props = $state({
    session: {
      id: "s1",
      project: "p1",
      status: { state: "working" },
      activity: call("npm test"),
      stuck: null,
    } as unknown as SessionInfo,
    messages: [],
    writing: false,
    root: null,
    disabled: false,
  });
  app = mount(LiveLine, { target: document.body, props });
  flushSync();
  const time = () => document.querySelector("[data-testid=task-live] .time")?.textContent ?? null;
  await vi.advanceTimersByTimeAsync(5000);
  flushSync();
  // Found running on opening: how long it ran is not known here.
  expect(time()).toBeNull();
  props.session = { ...props.session, activity: call("npm run build") } as unknown as SessionInfo;
  flushSync();
  await vi.advanceTimersByTimeAsync(3000);
  flushSync();
  expect(time()).toBe("· 3s");
  props.session = { ...props.session, stuck: { kind: "silent", minutes: 10 } } as unknown as SessionInfo;
  flushSync();
  expect(time()).toBeNull();
  vi.useRealTimers();
});
