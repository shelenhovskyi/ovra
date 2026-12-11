import { flushSync, mount, unmount } from "svelte";
import { expect, it } from "vitest";
import { ContextDrafts } from "../agents/context.svelte";
import { FakeAgentCore } from "../agents/fake-core";
import { AgentSessions } from "../agents/sessions.svelte";
import { claudeAccounts } from "../agents/setup/claude-accounts.svelte";
import { Composer } from "../home/new-task.svelte";
import type { Request } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

const settle = async () => {
  for (let i = 0; i < 4; i++) await Promise.resolve();
  flushSync();
};

it("one button by Start holds the plan's use, model, effort and, one press deeper, the account whose plan it shows", async () => {
  const core = new FakeAgentCore();
  core.accounts = [
    ...core.accounts,
    {
      account: { provider: "claude", id: "work", name: "Work", config_dir: "/home/me/.claude-work" },
      setup: core.setup,
    },
  ];
  const transport: Transport = {
    ...core,
    // Each account pays from its own plan.
    call: ((request: Request) =>
      request.method === "agents.plan_usage"
        ? Promise.resolve({
            type: "agents.plan_usage",
            data: {
              windows: [
                {
                  name: "5 hours",
                  used_percent: "account" in request.params && request.params.account === "work" ? 7 : 42,
                },
              ],
            },
          })
        : core.call(request)) as Transport["call"],
    onEvent: core.onEvent.bind(core),
  };
  const accounts = claudeAccounts(transport);
  await accounts.load("p1");
  const extras = { prefs: { planFirst: false, attempts: false, multiRepo: false }, startable: () => [] };
  const composer = new Composer(
    new AgentSessions(transport),
    accounts,
    new ContextDrafts(transport),
    () => "p1",
    extras,
  );
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace(), composer } });
  flushSync();
  const button = target.querySelector<HTMLButtonElement>("[data-testid=run-settings]");
  // All default: the words say so, as Claude's own box names its model.
  expect([button?.textContent, button?.getAttribute("aria-label")]).toEqual([
    "Default model",
    "Run settings: Default model",
  ]);
  button?.click();
  await settle();
  expect(target.querySelector("[role=meter]")?.getAttribute("aria-valuenow")).toBe("42");
  const radio = (group: string, name: string) =>
    [...target.querySelectorAll<HTMLButtonElement>(`[aria-label=${group}] [role=radio]`)].find(
      (b) => b.textContent === name,
    );
  radio("Model", "Fable")?.click();
  radio("Effort", "High")?.click();
  flushSync();
  expect([composer.model, composer.effort]).toEqual(["fable", "high"]);
  // The account list is one press under its row.
  expect(target.querySelectorAll("[role=menuitemradio]")).toHaveLength(0);
  [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.startsWith("Account"))?.click();
  flushSync();
  [...target.querySelectorAll<HTMLButtonElement>("[role=menuitemradio]")]
    .find((b) => b.textContent === "Work")
    ?.click();
  flushSync();
  expect(composer.account).toBe("work");
  await settle();
  expect(target.querySelector("[role=meter]")?.getAttribute("aria-valuenow")).toBe("7");
  expect(button?.textContent).toBe("WorkFableHigh");
  expect(button?.getAttribute("aria-label")).toBe("Run settings: Work, Fable, High");
  unmount(app);
  target.remove();
});
