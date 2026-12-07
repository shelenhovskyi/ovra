import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { CoreEvent, DbEntry, DbHistory, DbInfo } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import { canUndo, cell, dbName, resultLine, snapshotText } from "./data";
import { railItems } from "./model";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  localStorage.clear();
});

const dev: DbInfo = { id: "env:DATABASE_URL", kind: "sqlite", display: "dev.db", local: true };
const entry = (over: Partial<DbEntry>): DbEntry => ({
  n: 1,
  at_ms: 0,
  who: { kind: "agent", session: "t1" },
  db: dev.id,
  action: "read",
  text: "select 1",
  ...over,
});

it("says results, snapshots and cells in few words", () => {
  expect(dbName([dev], dev.id)).toBe("dev.db");
  expect(dbName([], "file:x.db")).toBe("file:x.db");
  expect(resultLine({ columns: [], rows: [], changed: 3 })).toBe("3 rows changed");
  expect(resultLine({ columns: [], rows: [], changed: 1 })).toBe("1 row changed");
  expect(resultLine({ columns: [], rows: [] })).toBe("Done");
  expect(resultLine({ columns: ["a"], rows: [] })).toBeNull();
  const snapshots = [{ id: "7", db: dev.id, at_ms: 0, bytes: 10, auto: true }];
  const taken = entry({ action: "snapshot", text: "Snapshot", snapshot: "7" });
  expect(snapshotText(taken, snapshots)).toBe("Snapshot before a schema change");
  expect(canUndo(taken, snapshots)).toBe(true);
  expect(canUndo({ ...taken, snapshot: "6" }, snapshots)).toBe(false);
  expect(canUndo({ ...taken, error: "disk full" }, snapshots)).toBe(false);
  expect(snapshotText(entry({ action: "restore", text: "Snapshot" }), snapshots)).toBe("Restored: Snapshot");
  expect(cell(null)).toBe("NULL");
  expect(cell("x".repeat(250))).toHaveLength(201);
});

it("shows Data only where there is a database: its results, the person's own statement, and Undo of a snapshot", async () => {
  const ids = (data: boolean) =>
    Object.values(railItems("t", { data }))
      .flat()
      .map((t) => t.id);
  expect(ids(false)).not.toContain("data");
  expect(ids(true)).toContain("data");
  const calls: { method: string; params: Record<string, unknown> }[] = [];
  const listeners: ((event: CoreEvent) => void)[] = [];
  const history: DbHistory = {
    entries: [
      entry({ n: 3, action: "snapshot", text: "Snapshot", snapshot: "1" }),
      entry({ n: 2, action: "change", text: "update t set a = 1", rows: { columns: [], rows: [], changed: 2 } }),
      entry({ n: 1, rows: { columns: ["id", "note"], rows: [["1", null]] } }),
    ],
    snapshots: [{ id: "1", db: dev.id, at_ms: 0, bytes: 10, auto: true }],
  };
  const transport: Transport = {
    call: ((request: { method: string; params: Record<string, unknown> }) => {
      calls.push(request);
      if (request.method === "db.list") return Promise.resolve({ type: "db.list", data: [dev] });
      if (request.method === "db.history") return Promise.resolve({ type: "db.history", data: history });
      if (request.method === "db.run") return Promise.resolve({ type: "db.rows", data: { columns: [], rows: [] } });
      if (request.method === "db.restore") return Promise.resolve({ type: "ok" });
      return new Promise(() => {});
    }) as unknown as Transport["call"],
    onEvent: (fn: (event: CoreEvent) => void) => {
      listeners.push(fn);
      return () => {};
    },
  };
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "app", root: "/work/app" } as never;
  workspace.setSide({ open: true, tab: "data", scope: "project" });
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  const settle = async () => {
    for (let i = 0; i < 6; i += 1) await Promise.resolve();
    flushSync();
  };
  await settle();
  expect(target.querySelector("[data-testid=side-tab-data]")?.getAttribute("aria-selected")).toBe("true");
  const rows = [...target.querySelectorAll("[data-testid=data-entry]")].map((li) =>
    li.textContent?.replace(/\s+/g, " ").trim(),
  );
  expect(rows[0]).toContain("Snapshot before a schema change");
  expect(rows[1]).toContain("2 rows changed");
  expect(rows[2]).toContain("idnote1NULL");

  const field = target.querySelector("[data-testid=data-sql]") as HTMLTextAreaElement;
  field.value = "select * from t";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  field.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", ctrlKey: true, bubbles: true }));
  await settle();
  expect(calls.find((c) => c.method === "db.run")?.params).toEqual({
    project: "p1",
    db: dev.id,
    sql: "select * from t",
  });

  (target.querySelector("[data-testid=data-undo]") as HTMLButtonElement).click();
  await settle();
  expect(calls.find((c) => c.method === "db.restore")?.params).toEqual({ project: "p1", snapshot: "1" });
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
