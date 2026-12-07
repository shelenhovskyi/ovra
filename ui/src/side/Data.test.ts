import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { DbEntry } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
});

const settle = async () => {
  for (let i = 0; i < 5; i++) await tick();
  flushSync();
};

it("says a refused statement once, in its line, without the error code", async () => {
  const entries: DbEntry[] = [];
  let recorded = true;
  const transport = {
    call: async (request: { method: string }) => {
      if (request.method === "db.list")
        return { data: [{ id: "file:dev.db", kind: "sqlite", display: "dev.db", local: true }] };
      if (request.method === "db.history") return { data: { entries: [...entries].reverse(), snapshots: [] } };
      const message = "psql: error: connection refused";
      if (recorded)
        entries.push({
          n: entries.length,
          at_ms: 0,
          who: { kind: "person" },
          db: "file:dev.db",
          action: "read",
          text: "select 1",
          error: message,
        });
      throw new CoreError({ code: "bad_request", message });
    },
    onEvent: () => () => {},
  } as unknown as Transport;
  app = mount(TestHost, { target: document.body, props: { transport, workspace: new Workspace(), data: true } });
  await settle();
  const sql = document.querySelector<HTMLTextAreaElement>("[data-testid=data-sql]");
  const run = async () => {
    if (!sql) throw new Error("no field");
    sql.value = "select 1";
    sql.dispatchEvent(new Event("input"));
    document.querySelector<HTMLButtonElement>("button[type=submit]")?.click();
    await settle();
  };
  await run();
  expect(document.querySelector("[data-testid=data-entry] .error")?.textContent).toBe(
    "psql: error: connection refused",
  );
  expect(document.querySelector("[role=alert]")).toBeNull();
  // Not recorded (the core refused before running it): said above the list, in its own words.
  recorded = false;
  await run();
  expect(document.querySelector("[role=alert]")?.textContent).toBe("psql: error: connection refused");
});
