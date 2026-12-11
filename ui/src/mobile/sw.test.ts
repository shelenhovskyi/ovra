import { expect, it } from "vitest";
import source from "../../public/sw.js?raw";
import { takeBackNotifications } from "./push";

type Shown = { tag: string; closed: boolean; close(): void };

/** Runs the service worker's source against a fake `self` and returns its push handler and what it shows. */
function serviceWorker(failing = false) {
  const shown: Shown[] = [];
  const handlers = new Map<string, (event: unknown) => void>();
  const self = {
    addEventListener: (type: string, handler: (event: unknown) => void) => handlers.set(type, handler),
    registration: {
      getNotifications: async ({ tag }: { tag: string }) => {
        if (failing) throw new Error("no notifications");
        return shown.filter((n) => n.tag === tag && !n.closed);
      },
      showNotification: async (_title: string, options: { tag: string }) => {
        const notification: Shown = {
          tag: options.tag,
          closed: false,
          close() {
            this.closed = true;
          },
        };
        shown.push(notification);
      },
    },
    location: { origin: "https://192.168.1.20:52044" },
  };
  new Function("self", "caches", source)(self, {});
  const push = async (data: unknown) => {
    let done: Promise<unknown> = Promise.resolve();
    handlers.get("push")?.({ data: { json: () => data }, waitUntil: (p: Promise<unknown>) => (done = p) });
    await done;
  };
  return { shown, push };
}

it("a push takes back the notifications of kinds handled since, and only those", async () => {
  const sw = serviceWorker();
  await sw.push({ kind: "approval", id: "a", handled: ["question"] });
  await sw.push({ kind: "question", id: "b", handled: [] });
  await sw.push({ kind: "failed", id: "c", handled: ["approval", "nonsense", "question"] });
  expect(sw.shown.map((n) => [n.tag, n.closed])).toEqual([
    ["approval", true],
    ["question", true],
    ["failed", false],
  ]);
  // The kind being pushed is never taken back by its own push.
  await sw.push({ kind: "failed", id: "d", handled: ["failed"] });
  expect(sw.shown.filter((n) => !n.closed).map((n) => n.tag)).toEqual(["failed", "failed"]);
});

it("a push still shows when taking back fails", async () => {
  const sw = serviceWorker(true);
  await sw.push({ kind: "review", id: "a", handled: ["approval"] });
  expect(sw.shown.map((n) => n.tag)).toEqual(["review"]);
});

it("the app on screen takes back every notification", async () => {
  const closed: number[] = [];
  const shown = [0, 1].map((i) => ({ close: () => closed.push(i) }));
  await takeBackNotifications({ getNotifications: async () => shown as unknown as Notification[] });
  await takeBackNotifications(undefined);
  expect(closed).toEqual([0, 1]);
});
