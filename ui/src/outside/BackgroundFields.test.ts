import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import type { LaunchSettings } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
let target: HTMLElement;

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
});

async function settle() {
  flushSync();
  for (let i = 0; i < 4; i++) await Promise.resolve();
  flushSync();
}

const field = (id: string) => target.querySelector<HTMLInputElement>(`[data-testid=${id}]`);

/** The desktop app's window, with the app's rule: login on turns stay on. */
function inApp(refuse: string | null = null) {
  const core = new FakeAgentCore();
  let now: LaunchSettings = { login: false, stay: false };
  const asked: (Partial<LaunchSettings> | undefined)[] = [];
  Object.assign(core, {
    setAttention: async () => {},
    launchSettings: async (change?: Partial<LaunchSettings>) => {
      asked.push(change);
      if (change && refuse) throw new Error(refuse);
      if (change)
        now = {
          login: change.login ?? now.login,
          stay: change.stay ?? (now.stay || change.login === true),
        };
      return now;
    },
  });
  app = mount(TestHost, {
    target,
    props: { transport: core, workspace: new Workspace() },
  });
  return asked;
}

it("starts with both off and shows what the app did with a change", async () => {
  const asked = inApp();
  await settle();
  expect(field("background-login")?.checked).toBe(false);
  expect(field("background-stay")?.checked).toBe(false);
  field("background-login")?.click();
  await settle();
  expect(asked.at(-1)).toEqual({ login: true });
  expect(field("background-login")?.checked).toBe(true);
  expect(field("background-stay")?.checked).toBe(true);
  field("background-stay")?.click();
  await settle();
  expect(asked.at(-1)).toEqual({ stay: false });
  expect(field("background-stay")?.checked).toBe(false);
});

it("says the app's words when it cannot change a switch, and leaves it as it was", async () => {
  inApp("Ovra could not change Open at login: denied");
  await settle();
  field("background-login")?.click();
  await settle();
  expect(field("background-error")?.textContent).toBe("Ovra could not change Open at login: denied");
  expect(field("background-login")?.checked).toBe(false);
});
