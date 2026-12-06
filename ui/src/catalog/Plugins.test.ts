import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { CatalogItem, Market, Plugin, Request } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

const RULES: CatalogItem = {
  kind: "rules",
  name: "AGENTS.md",
  description: "Shared rules.",
  path: "AGENTS.md",
  agents: ["claude"],
  loads: "agent",
  fields: [],
  files: [],
  problem: null,
};
const MINE: Plugin = {
  agent: "claude",
  id: "commit@claude-plugins-official",
  name: "commit",
  marketplace: "claude-plugins-official",
  version: "1.0.0",
  description: "Commits for you.",
  yours: true,
  runs_code: false,
  brings: {
    skills: [],
    commands: ["/commit"],
    subagents: [],
    hooks: [],
    servers: [],
    other: [],
  },
  problem: null,
  here: { on: true },
};
const KEPT_OFF: Plugin = {
  ...MINE,
  id: "lint@acme",
  name: "lint",
  marketplace: "acme",
  yours: false,
  runs_code: true,
  brings: {
    skills: ["fix"],
    commands: [],
    subagents: [],
    hooks: [{ event: "PostToolUse", matcher: "Edit", command: "npx lint" }],
    servers: [
      {
        name: "docs",
        description: "https://docs.example.com/mcp",
        host: "docs.example.com",
      },
    ],
    other: [],
  },
  here: { on: false },
};
const MARKET: Market = {
  plugins: [
    {
      id: "design@claude-plugins-official",
      name: "design",
      marketplace: "claude-plugins-official",
      description: "Designs pages.",
      version: null,
      source: "anthropics/claude-plugins-official",
      command: "make plugin",
      installed: false,
      blocked: null,
    },
  ],
  total: 120,
  named: [{ name: "acme", source: "acme/plugins", blocked: null }],
};

let cleanup: (() => void)[] = [];

afterEach(() => {
  for (const off of cleanup) off();
  cleanup = [];
});

async function settle(): Promise<void> {
  for (let i = 0; i < 4; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

function setup(plugins: Plugin[]) {
  const calls: Request[] = [];
  const transport: Transport = {
    call: ((request: Request) => {
      calls.push(request);
      switch (request.method) {
        case "catalog.list":
          return Promise.resolve({
            type: "catalog.items",
            data: { items: [RULES], plugins },
          });
        case "catalog.market":
          return Promise.resolve({ type: "catalog.market", data: MARKET });
        case "fs.read_file":
          return Promise.resolve({
            type: "fs.file",
            data: {
              path: request.params.path,
              size: 1,
              mtime_ms: 1,
              body: { kind: "text", text: "Rules" },
            },
          });
        default:
          return Promise.resolve({ type: "ok" });
      }
    }) as Transport["call"],
    onEvent: () => () => {},
  };
  const workspace = new Workspace();
  workspace.project = {
    id: "p1",
    name: "demo",
    root: "/demo",
    last_opened_ms: null,
    trusted: true,
  };
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport, workspace } });
  cleanup.push(() => {
    void unmount(app);
    target.remove();
  });
  return { target, calls };
}

function button(target: HTMLElement, label: string): HTMLButtonElement | undefined {
  return [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim().startsWith(label));
}

const sent = (calls: Request[], method: string) =>
  calls.filter((c) => c.method === method).map((c) => ("params" in c ? c.params : null));

it("shows what a plugin brings and turns it off here at once", async () => {
  const { target, calls } = setup([MINE, KEPT_OFF]);
  await settle();
  const plugins = target.querySelector("[data-testid=catalog-plugins]")?.textContent ?? "";
  expect(plugins).toContain("commit");
  expect(plugins).toMatch(/lint\s*Off/);
  button(target, "lint")?.click();
  await settle();
  const detail = target.querySelector("[data-testid=plugin-detail]")?.textContent ?? "";
  expect(detail).toContain("Plugin · Claude · acme");
  expect(detail).toContain("After a tool runs");
  expect(detail).toContain("npx lint");
  expect(detail).toContain("do not get a plugin's tool servers yet");

  button(target, "commit")?.click();
  await settle();
  target.querySelector<HTMLInputElement>("[data-testid=plugin-switch]")?.click();
  await settle();
  expect(sent(calls, "catalog.set_plugin")).toEqual([
    { project: "p1", id: "commit@claude-plugins-official", on: false },
  ]);
});

it("asks before turning on a plugin the person keeps off", async () => {
  const { target, calls } = setup([KEPT_OFF]);
  await settle();
  button(target, "lint")?.click();
  await settle();
  target.querySelector<HTMLInputElement>("[data-testid=plugin-switch]")?.click();
  await settle();
  expect(sent(calls, "catalog.set_plugin")).toEqual([]);
  expect(target.querySelector("[data-testid=plugin-confirm]")?.textContent).toContain(
    "with your rights where there is no sandbox",
  );
  target.querySelector<HTMLButtonElement>("[data-testid=plugin-turn-on]")?.click();
  await settle();
  expect(sent(calls, "catalog.set_plugin")).toEqual([{ project: "p1", id: "lint@acme", on: true }]);
});

it("browses, adds the project's marketplace and installs after saying what happens", async () => {
  const { target, calls } = setup([]);
  await settle();
  target.querySelector<HTMLButtonElement>("[data-testid=catalog-browse]")?.click();
  await settle();
  const market = target.querySelector("[data-testid=plugin-market]")?.textContent ?? "";
  expect(market).toContain("Designs pages.");
  expect(market).toContain("1 of 120");
  expect(sent(calls, "catalog.market")).toEqual([{ project: "p1", query: "" }]);

  button(target, "Add")?.click();
  await settle();
  expect(sent(calls, "catalog.add_marketplace")).toEqual([{ project: "p1", name: "acme", source: "acme/plugins" }]);

  button(target, "Install")?.click();
  await settle();
  expect(target.querySelector("[data-testid=market-confirm]")?.textContent).toContain(
    "claude plugin install design@claude-plugins-official",
  );
  // The command its install runs, before the press that accepts it.
  expect(target.querySelector("[data-testid=market-command] code")?.textContent).toBe("make plugin");
  expect(sent(calls, "catalog.install")).toEqual([]);
  target.querySelector<HTMLButtonElement>("[data-testid=market-install]")?.click();
  await settle();
  expect(sent(calls, "catalog.install")).toEqual([
    { project: "p1", id: "design@claude-plugins-official", command: "make plugin" },
  ]);
  expect(target.querySelector("[data-testid=plugin-market]")).toBeNull();
});
