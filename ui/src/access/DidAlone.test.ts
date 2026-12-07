import { flushSync, mount, unmount } from "svelte";
import { expect, it } from "vitest";
import type { AuditEntry, Request, SessionInfo } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { FakePolicyCore } from "../policy/fake-policy";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

async function settle(): Promise<void> {
  for (let i = 0; i < 6; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

it("puts what Full access allowed in a box, folds the rest into one line, and opens a line to its whole input", async () => {
  const core = new FakePolicyCore();
  core.rules.set("p1", []);
  const long = `make run open=learn scenario=default args="-latency 0" ${"x".repeat(200)}`;
  const call = (seq: number, rule: string, command: string): AuditEntry => ({
    seq,
    at_ms: Date.now(),
    project: "p1",
    session: "s1",
    event: {
      kind: "tool_decided",
      tool: "Bash",
      input: { kind: "json", text: JSON.stringify({ command }) },
      allowed: true,
      by: { kind: "policy", rule },
    },
  });
  const entries = [call(1, "full access", long), call(2, "quiet mode", "git log"), call(3, "full access", "ls")];
  const transport: Transport = {
    call: ((request: Request): Promise<unknown> => {
      if (request.method.startsWith("policy.")) return core.call(request);
      if (request.method === "audit.list") return Promise.resolve({ type: "audit.entries", data: entries });
      return new Promise(() => {});
    }) as unknown as Transport["call"],
    onEvent: (listener) => core.onEvent(listener),
  };
  const did = { id: "s1", project: "p1", title: "Fix it", status: { state: "working" } } as unknown as SessionInfo;
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace(), did } });
  await settle();

  const look = target.querySelector("section.look");
  expect(look?.querySelector("h3")?.textContent).toBe("Allowed by Full access");
  const rows = [...(look?.querySelectorAll<HTMLButtonElement>(".row") ?? [])];
  expect(rows.map((r) => r.querySelector("code")?.textContent)).toEqual(["ls", long]);
  const fold = target.querySelector<HTMLButtonElement>(".fold");
  expect(fold?.textContent?.trim()).toBe("In the project: ran 1 command");
  expect(fold?.getAttribute("aria-expanded")).toBe("false");
  fold?.click();
  flushSync();
  expect(target.querySelectorAll("section:not(.look) .row:not(.fold)")).toHaveLength(1);
  const first = rows[1];
  expect(first?.querySelector(".what")?.classList.contains("whole")).toBe(false);
  first?.click();
  flushSync();
  expect(first?.getAttribute("aria-expanded")).toBe("true");
  expect(first?.querySelector(".what")?.classList.contains("whole")).toBe(true);
  // Today's calls show the time only.
  expect(first?.querySelector("time")?.textContent).toMatch(/^\d\d:\d\d$/);
  unmount(app);
  target.remove();
});

it("names who made each call when a task's parts made them, so the same step twice reads as two", async () => {
  const core = new FakePolicyCore();
  core.rules.set("p1", []);
  const wrote = (seq: number, session: string): AuditEntry => ({
    seq,
    at_ms: Date.now(),
    project: "p1",
    session,
    event: {
      kind: "tool_decided",
      tool: "Write",
      input: { kind: "file", path: "SIGN_IN.md", sha256: "0" },
      allowed: true,
      by: { kind: "policy", rule: "full access" },
    },
  });
  let entries = [wrote(1, "s2"), wrote(2, "s3")];
  const transport: Transport = {
    call: ((request: Request): Promise<unknown> => {
      if (request.method.startsWith("policy.")) return core.call(request);
      if (request.method === "audit.list") return Promise.resolve({ type: "audit.entries", data: entries });
      return new Promise(() => {});
    }) as unknown as Transport["call"],
    onEvent: (listener) => core.onEvent(listener),
  };
  const did = { id: "s1", project: "p1", title: "Plan it", status: { state: "working" } } as unknown as SessionInfo;
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace(), did } });
  await settle();
  expect(target.querySelectorAll("[data-testid=did-alone-who]")).toHaveLength(2);
  unmount(app);
  // One session's calls need no name.
  entries = [wrote(1, "s1"), wrote(2, "s1")];
  const again = mount(TestHost, { target, props: { transport, workspace: new Workspace(), did } });
  await settle();
  // The same file written twice by one agent is one line.
  expect(target.querySelectorAll("section.look .row")).toHaveLength(1);
  expect(target.querySelectorAll("[data-testid=did-alone-who]")).toHaveLength(0);
  unmount(again);
  target.remove();
});
