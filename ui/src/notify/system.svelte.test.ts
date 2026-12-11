import { describe, expect, it, vi } from "vitest";
import type { AppNotice, AppNotices, NoticePermission, NoticePressed, Transport } from "../lib/transport";
import { AppSystemNotifications, notifyPrefs, type SystemNotifications, systemNotifications } from "./system.svelte";

function app(permission: NoticePermission) {
  const shown: AppNotice[] = [];
  const closed: string[] = [];
  let press: (p: NoticePressed) => void = () => {};
  const notices: AppNotices = {
    permission: async () => permission,
    request: async () => {
      permission = "granted";
      return permission;
    },
    show: async (notice) => {
      shown.push(notice);
    },
    close: async (tag) => {
      closed.push(tag);
    },
    settings: async () => {},
    onPressed: (listener) => {
      press = listener;
      return () => {};
    },
  };
  return { notices, shown, closed, press: (p: NoticePressed) => press(p) };
}

function web(): SystemNotifications & { shown: string[] } {
  const shown: string[] = [];
  return {
    shown,
    permission: () => "granted",
    request: async () => "granted",
    show: (_title, body) => shown.push(body),
    close: () => {},
    inForeground: () => false,
  };
}

describe("the app's notifications", () => {
  it("asks the system, shows a request with its buttons and answers only that request", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    const fake = app("default");
    const system = new AppSystemNotifications(fake.notices, web());
    await system.ready;
    expect(system.asksItself).toBe(true);
    expect(system.permission()).toBe("default");
    expect(await system.request()).toBe("granted");
    const open = vi.fn();
    const answer = vi.fn();
    system.show("Fix login", "Wants to run a command:\nls", "needs:s1", open, {
      thread: "s1",
      ask: { id: "p1", buttons: [{ label: "Allow once" }, { label: "Deny", destructive: true }], answer },
    });
    expect(fake.shown).toEqual([
      {
        tag: "needs:s1",
        title: "Fix login",
        body: "Wants to run a command:\nls",
        thread: "s1",
        ask: "p1",
        buttons: [{ label: "Allow once" }, { label: "Deny", destructive: true }],
      },
    ]);
    // Within a moment of showing, a press was meant for what it said before.
    fake.press({ tag: "needs:s1", ask: "p1", action: "button", button: 0 });
    expect(answer).not.toHaveBeenCalled();
    vi.setSystemTime(Date.now() + 1000);
    // A press on an older notification never answers a newer request; nor a
    // button it never had, nor a reply it never offered.
    fake.press({ tag: "needs:s1", ask: "p0", action: "button", button: 0 });
    fake.press({ tag: "needs:s1", ask: null, action: "button", button: 1 });
    fake.press({ tag: "needs:s1", ask: "p1", action: "button", button: 2 });
    fake.press({ tag: "needs:s1", ask: "p1", action: "reply", text: "yes" });
    expect(answer).not.toHaveBeenCalled();
    fake.press({ tag: "needs:s1", ask: "p1", action: "button", button: 1 });
    expect(answer).toHaveBeenCalledExactlyOnceWith({ button: 1 });
    fake.press({ tag: "needs:s1", ask: "p1", action: "open" });
    expect(open).toHaveBeenCalledOnce();
    system.close("needs:s1");
    expect(fake.closed).toEqual(["needs:s1"]);
    // Taken back: a late press does nothing.
    fake.press({ tag: "needs:s1", ask: "p1", action: "button", button: 0 });
    expect(answer).toHaveBeenCalledOnce();
    vi.useRealTimers();
  });

  it("uses the page's notifications where the app has none", async () => {
    const fake = app("unsupported");
    const page = web();
    const system = new AppSystemNotifications(fake.notices, page);
    await system.ready;
    expect(system.asksItself).toBe(false);
    system.show("Fix login", "done", "task:t1", () => {});
    expect(page.shown).toEqual(["done"]);
    expect(fake.shown).toEqual([]);
  });

  it("shows nothing while the person turned them off", async () => {
    const fake = app("granted");
    const transport = { notices: fake.notices } as unknown as Transport;
    const system = systemNotifications(transport);
    await Promise.resolve();
    await Promise.resolve();
    notifyPrefs.system = false;
    system.show("Fix login", "done", "task:t1", () => {});
    notifyPrefs.system = true;
    system.show("Fix login", "done again", "task:t1", () => {});
    expect(fake.shown.map((n) => n.body)).toEqual(["done again"]);
  });

  it("never puts a key or access code in a notification, which has no Show", async () => {
    const fake = app("granted");
    const transport = { notices: fake.notices } as unknown as Transport;
    const system = systemNotifications(transport);
    await Promise.resolve();
    await Promise.resolve();
    system.show("Pod link", "Open https://pod.example/?code=0uR9SaDIjpjf", "task:t2", () => {});
    expect(fake.shown.at(-1)?.body).toBe("Open https://pod.example/?code=••••••");
  });
});
