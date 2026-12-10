import { mount, unmount } from "svelte";
import { expect, it } from "vitest";
import type { ConnectionStatus, Transport } from "../lib/transport";
import Offline from "./Offline.svelte";
import { loadReached, reachedWords, saveReached } from "./offline";
import { Phone } from "./phone.svelte";

it("says when the computer was last reached", () => {
  const now = 10 * 24 * 3_600_000;
  expect(reachedWords(null, now)).toBeNull();
  expect(reachedWords(now - 20_000, now)).toBe("Last reached just now");
  expect(reachedWords(now - 5 * 60_000, now)).toBe("Last reached 5 min ago");
  expect(reachedWords(now - 3 * 3_600_000, now)).toBe("Last reached 3 h ago");
  expect(reachedWords(now - 3 * 24 * 3_600_000, now)).toBe("Last reached 3 days ago");
  const kept = new Map<string, string>();
  const store = { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => void kept.set(k, v) };
  expect(loadReached(store)).toBeNull();
  saveReached(1234, store);
  expect(loadReached(store)).toBe(1234);
});

it("is unreachable after a failed try until the computer answers, which it remembers", () => {
  let tell: (status: ConnectionStatus) => void = () => {};
  const transport = {
    onEvent: () => () => {},
    onStatus: (listener: (status: ConnectionStatus) => void) => {
      tell = listener;
      return () => {};
    },
    call: () => new Promise(() => {}),
  } as unknown as Transport;
  const phone = new Phone(transport);
  expect(phone.unreachable).toBe(false);
  tell("closed");
  tell("connecting");
  expect(phone.unreachable).toBe(true);
  localStorage.removeItem("ovra.phone.reached");
  tell("open");
  expect(phone.unreachable).toBe(false);
  expect(loadReached()).not.toBeNull();

  const target = document.body.appendChild(document.createElement("div"));
  let reloaded = false;
  const app = mount(Offline, { target, props: { reload: () => (reloaded = true) } });
  expect(target.textContent).toContain("Last reached just now");
  target.querySelector("button")?.click();
  expect(reloaded).toBe(true);
  unmount(app);
  target.remove();
});
