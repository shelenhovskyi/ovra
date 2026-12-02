import { flushSync, mount, unmount } from "svelte";
import { expect, it } from "vitest";
import type { Request, SessionInfo } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

it("a task's word opens why and changes the whole task's level at once", async () => {
  const sent: Request[] = [];
  const transport: Transport = {
    call: ((request: Request): Promise<unknown> => {
      sent.push(request);
      if (request.method === "agents.set_level") return Promise.resolve({ type: "ok" });
      return new Promise(() => {});
    }) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  const session = {
    id: "s1",
    project: "p1",
    agent: "claude",
    title: "Fix the chart",
    mode: "isolated",
    status: { state: "working" },
    model: "sonnet",
    effort: "medium",
    pick: { by: "coordinator", why: "A small change in 2 files; tests exist." },
  } as unknown as SessionInfo;
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace(), session } });
  flushSync();
  const word = target.querySelector<HTMLButtonElement>("[data-testid=task-level]");
  expect(word?.textContent).toBe("Sonnet · medium");
  word?.click();
  flushSync();
  expect(target.querySelector("[data-testid=level-why]")?.textContent?.trim()).toBe(
    "Picked by the Coordinator: A small change in 2 files; tests exist.",
  );
  const long = [...target.querySelectorAll<HTMLButtonElement>("[role=radio]")].find((b) => b.textContent === "Long");
  expect(long?.disabled).toBe(false);
  const opus = [...target.querySelectorAll<HTMLButtonElement>("[role=radio]")].find((b) => b.textContent === "Opus");
  opus?.click();
  await Promise.resolve();
  expect(sent.filter((r) => r.method === "agents.set_level")).toEqual([
    { method: "agents.set_level", params: { session: "s1", level: { model: "opus", effort: "medium" } } },
  ]);
  const haiku = [...target.querySelectorAll<HTMLButtonElement>("[role=radio]")].find((b) => b.textContent === "Haiku");
  long?.click();
  haiku?.click();
  await Promise.resolve();
  expect(sent.at(-1)).toEqual({
    method: "agents.set_level",
    params: { session: "s1", level: { model: "haiku", effort: "medium" } },
  });
  unmount(app);
  target.remove();
});

it("another provider's task shows no word", () => {
  const transport = { call: () => new Promise(() => {}), onEvent: () => () => {} } as unknown as Transport;
  const session = { id: "s1", project: "p1", agent: "gemini", status: { state: "idle" } } as unknown as SessionInfo;
  const target = document.createElement("div");
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace(), session } });
  flushSync();
  expect(target.querySelector("[data-testid=task-level]")).toBeNull();
  unmount(app);
});
