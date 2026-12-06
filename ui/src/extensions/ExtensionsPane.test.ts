import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { CoreEvent, ExtInspected, ExtRow, Request } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) {
  this.open = true;
};

const CSV: ExtRow = {
  id: "acme.csv-table",
  name: "CSV table",
  version: "1.2.0",
  description: "<b>Tables</b> for your data.",
  sentences: ['Shows .csv files you open as "Table". It sees only that file.', "It can change that file."],
  on: true,
  off_here: false,
  state: "ready",
  needs_sandbox: false,
  unsandboxed: false,
};

const SEEN: ExtInspected = {
  id: CSV.id,
  name: CSV.name,
  version: "1.3.0",
  description: CSV.description,
  sentences: CSV.sentences,
  hash: "ab12",
  asks: true,
  needs_sandbox: false,
};

let cleanup: (() => void) | null = null;
afterEach(() => {
  cleanup?.();
  cleanup = null;
  document.body.innerHTML = "";
});

async function settle(): Promise<void> {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

function show(opts: { rows?: ExtRow[]; seen?: ExtInspected; picker?: boolean; project?: boolean } = {}) {
  const calls: Request[] = [];
  const listeners = new Set<(event: CoreEvent) => void>();
  let rows = opts.rows ?? [CSV];
  const transport: Transport = {
    call: ((request: Request) => {
      calls.push(request);
      switch (request.method) {
        case "ext.list":
          return Promise.resolve({ type: "ext.list", data: rows });
        case "ext.inspect":
          return Promise.resolve({ type: "ext.inspected", data: opts.seen ?? SEEN });
        case "projects.folders":
          return Promise.resolve({ type: "projects.folders", data: { path: "/home/a", parent: "/home", folders: [] } });
        default:
          return Promise.resolve({ type: "ok" });
      }
    }) as Transport["call"],
    onEvent: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    ...(opts.picker === false ? {} : { pickFolder: () => Promise.resolve("/home/a/csv") }),
  };
  const workspace = new Workspace();
  if (opts.project !== false)
    workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(TestHost, { target, props: { transport, workspace } });
  cleanup = () => unmount(app);
  const q = <T extends HTMLElement>(selector: string) => target.querySelector<T>(selector);
  return {
    target,
    q,
    calls,
    sent: (method: string) => calls.filter((c) => c.method === method).map((c) => ("params" in c ? c.params : null)),
    setRows: (next: ExtRow[]) => {
      rows = next;
      for (const listener of listeners) listener({ type: "ext.changed" });
    },
    click: async (selector: string) => {
      q(selector)?.click();
      await settle();
    },
  };
}

it("lists each extension with what it brings first and a switch", async () => {
  const t = show();
  await settle();
  expect(t.sent("ext.list")).toEqual([{ project: "p1" }]);
  const row = t.q("[data-ext='acme.csv-table']");
  expect(row?.querySelector(".name")?.textContent).toBe("CSV table");
  expect(row?.querySelector(".hint")?.textContent).toBe(CSV.sentences[0]);
  row?.querySelector<HTMLInputElement>("[role=switch]")?.click();
  await settle();
  expect(t.sent("ext.set")).toEqual([{ id: CSV.id, on: false }]);

  t.setRows([{ ...CSV, on: false, state: "changed" }]);
  await settle();
  const off = t.q<HTMLInputElement>("[data-ext='acme.csv-table'] [role=switch]");
  expect(off?.disabled).toBe(true);
  expect(t.q("[data-ext='acme.csv-table'] .hint")?.textContent).toMatch(/^Its files changed/);
});

it("shows what a picked folder brings and adds it only on Add", async () => {
  const t = show({ rows: [] });
  await settle();
  expect(t.q("[data-testid=ext-rows]")).toBeNull();
  await t.click("[data-testid=ext-add-folder]");
  expect(t.sent("ext.inspect")).toEqual([{ folder: "/home/a/csv" }]);
  expect([...t.target.querySelectorAll("[data-testid=ext-sentences] li")].map((li) => li.textContent)).toEqual(
    CSV.sentences,
  );
  // The extension's own words are text, apart from Ovra's sentences.
  expect(t.q("[data-testid=ext-description]")?.textContent).toBe("<b>Tables</b> for your data.");
  expect(t.target.querySelector("b")).toBeNull();
  expect(t.sent("ext.add")).toEqual([]);

  await t.click("[data-testid=ext-add]");
  expect(t.sent("ext.add")).toEqual([{ folder: "/home/a/csv", hash: "ab12" }]);
  expect(t.q("[data-testid=ext-picked]")).toBeNull();
});

it("replaces at once an update that brings nothing more, in one line", async () => {
  const quiet = show({ seen: { ...SEEN, asks: false, replaces: "1.2.0" } });
  await settle();
  await quiet.click("[data-testid=ext-add-folder]");
  expect(quiet.sent("ext.add")).toEqual([{ folder: "/home/a/csv", hash: "ab12" }]);
  expect(quiet.q("[data-testid=ext-replaced]")?.textContent).toBe("Replaces CSV table 1.2.0 with 1.3.0");
  expect(quiet.q("[data-testid=ext-picked]")).toBeNull();
});

it("opens Ovra's folder browser where there is no system dialog", async () => {
  const t = show({ picker: false });
  await settle();
  await t.click("[data-testid=ext-add-folder]");
  expect(document.querySelector("[data-testid=folder-browser]")).not.toBeNull();
  expect(t.sent("projects.folders")).toEqual([{}]);
});

it("an extension's page turns it off here and removes it with an Undo", async () => {
  const t = show();
  await settle();
  await t.click("[data-ext='acme.csv-table'] .open");
  expect(t.q("[data-testid=ext-page]")).not.toBeNull();
  await t.click("[data-testid=ext-off-here]");
  expect(t.sent("ext.set_here")).toEqual([{ id: CSV.id, project: "p1", on: false }]);

  await t.click("[data-testid=ext-remove]");
  expect(t.sent("ext.remove")).toEqual([{ id: CSV.id }]);
  expect(t.q("[data-testid=ext-page]")).toBeNull();
  expect(t.q("[data-testid=ext-removed]")?.textContent?.trim()).toBe("CSV table removed · Undo");
  await t.click("[data-testid=ext-removed] button");
  expect(t.sent("ext.undo_remove")).toEqual([{ id: CSV.id }]);
  expect(t.q("[data-testid=ext-removed]")).toBeNull();
});

it("has no project switch without a project", async () => {
  const t = show({ project: false });
  await settle();
  expect(t.sent("ext.list")).toEqual([{}]);
  await t.click("[data-ext='acme.csv-table'] .open");
  expect(t.q("[data-testid=ext-page]")).not.toBeNull();
  expect(t.q("[data-testid=ext-off-here]")).toBeNull();
});

it("an extension's page says when it waits for the sandbox and links to Access", async () => {
  const { settings } = await import("../settings/panes.svelte");
  const t = show({ rows: [{ ...CSV, needs_sandbox: true }] });
  await settle();
  await t.click("[data-ext='acme.csv-table'] .open");
  const note = t.q("[data-testid=ext-needs-sandbox]");
  expect(note?.textContent?.replace(/\s+/g, " ").trim()).toBe("Runs only with the sandbox on. Access");
  await t.click("[data-testid=ext-needs-sandbox] button");
  expect(settings.pane).toBe("access");

  t.setRows([CSV]);
  await settle();
  expect(t.q("[data-testid=ext-needs-sandbox]")).toBeNull();
});

it("an extension's page says where its screens work", async () => {
  const t = show({ rows: [{ ...CSV, screens_off: "app" }] });
  await settle();
  await t.click("[data-ext='acme.csv-table'] .open");
  expect(t.q("[data-testid=ext-screens-off]")?.textContent?.trim()).toBe("Screens work in the Ovra app.");
  t.setRows([{ ...CSV, screens_off: "not_here" }]);
  await settle();
  expect(t.q("[data-testid=ext-screens-off]")?.textContent?.trim()).toBe("Screens are not ready on this system yet.");
  t.setRows([CSV]);
  await settle();
  expect(t.q("[data-testid=ext-screens-off]")).toBeNull();
});
