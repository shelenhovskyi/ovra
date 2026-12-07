import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { CatalogItem, Project, Request, ServerUse } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import TurnOnAll from "./TurnOnAll.svelte";

const OFF: ServerUse = { on: false, changed: false, blocked: null, host: null, tools: [] };

function server(name: string, use: ServerUse, description = `npx ${name}-mcp`): CatalogItem {
  return {
    kind: "mcp_server",
    name,
    description,
    path: ".mcp.json",
    agents: ["claude"],
    loads: "not_in_ovra",
    fields: [],
    files: [],
    problem: null,
    server: use,
  };
}

const PROJECT: Project = { id: "p1", name: "app", root: "/app", last_opened_ms: null, trusted: true };

let cleanup: (() => void)[] = [];

afterEach(() => {
  for (const off of cleanup) off();
  cleanup = [];
  localStorage.clear();
});

async function settle(): Promise<void> {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
}

function show(items: CatalogItem[], project: Project = PROJECT) {
  const calls: Request[] = [];
  const transport: Transport = {
    call: ((request: Request) => {
      calls.push(request);
      if (request.method === "catalog.list") {
        return Promise.resolve({ type: "catalog.items", data: { items, plugins: [] } });
      }
      return Promise.resolve({ type: "ok" });
    }) as Transport["call"],
    onEvent: () => () => {},
  };
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TurnOnAll, { target, props: { transport, project } });
  cleanup.push(() => {
    void unmount(app);
    target.remove();
  });
  const $ = <T extends Element>(id: string) => target.querySelector<T>(`[data-testid=${id}]`);
  return { target, calls, $ };
}

it("turns on every server never turned on, after listing what each runs or reaches", async () => {
  const view = show([
    server("db", OFF),
    server("docs", { ...OFF, host: "docs.example" }, "https://docs.example/mcp"),
    server("old", { ...OFF, changed: true }),
    server("vars", { ...OFF, blocked: "Needs TOKEN." }),
    server("live", { ...OFF, on: true }),
  ]);
  await settle();
  const text = view.$("servers-all")?.textContent ?? "";
  expect(text).toContain("runs npx db-mcp");
  expect(text).toContain("reaches docs.example");
  // A changed server is looked at one by one; a blocked one cannot be given.
  expect(text).not.toContain("old");
  expect(text).not.toContain("vars");
  view.$<HTMLButtonElement>("servers-all-on")?.click();
  await settle();
  expect(view.calls.filter((c) => c.method === "catalog.set_server")).toEqual([
    { method: "catalog.set_server", params: { project: "p1", name: "db", on: true } },
    { method: "catalog.set_server", params: { project: "p1", name: "docs", on: true } },
  ]);
});

it("says nothing before trust, and Not now holds until a new server comes", async () => {
  const untrusted = show([server("db", OFF)], { ...PROJECT, trusted: false });
  await settle();
  expect(untrusted.$("servers-all")).toBeNull();
  expect(untrusted.calls).toEqual([]);

  const first = show([server("db", OFF)]);
  await settle();
  first.target.querySelector<HTMLButtonElement>(".quiet")?.click();
  flushSync();
  expect(first.$("servers-all")).toBeNull();
  const again = show([server("db", OFF)]);
  await settle();
  expect(again.$("servers-all")).toBeNull();
  const more = show([server("db", OFF), server("git", OFF)]);
  await settle();
  expect(more.$("servers-all")).not.toBeNull();
});
