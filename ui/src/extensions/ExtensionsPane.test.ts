import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { CoreEvent, ExtInspected, ExtRow, Request } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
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

function show(
  opts: {
    rows?: ExtRow[];
    seen?: ExtInspected;
    picker?: boolean;
    project?: boolean;
    refuse?: string;
    refuseSetting?: string;
    /** This computer has a sandbox. */
    sandbox?: boolean;
    /** The setup check never answers. */
    unchecked?: boolean;
  } = {},
) {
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
          if (opts.refuse) return Promise.reject(new CoreError({ code: "bad_request", message: opts.refuse }));
          return Promise.resolve({ type: "ext.inspected", data: opts.seen ?? SEEN });
        case "ext.set_setting":
          if (opts.refuseSetting)
            return Promise.reject(new CoreError({ code: "bad_request", message: opts.refuseSetting }));
          return Promise.resolve({ type: "ok" });
        case "setup.check": {
          if (opts.unchecked) return new Promise(() => {});
          const sandbox = opts.sandbox ? { state: "available", quiet: true } : { state: "unavailable", reason: "off" };
          return Promise.resolve({ type: "setup.report", data: { sandbox, sandbox_switch: true } });
        }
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
  expect(t.q("[data-testid=ext-empty]")).toBeNull();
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
  // An empty list says what an extension is and which folder to add, once, until a folder is picked.
  expect(t.q("[data-testid=ext-empty]")?.textContent).toContain("ovra-extension.json");
  await t.click("[data-testid=ext-add-folder]");
  expect(t.q("[data-testid=ext-empty]")).toBeNull();
  expect(t.sent("ext.inspect")).toEqual([{ folder: "/home/a/csv" }]);
  expect([...t.target.querySelectorAll("[data-testid=ext-sentences] li")].map((li) => li.textContent)).toEqual(
    CSV.sentences,
  );
  // The extension's own words are text, apart from Ovra's sentences.
  expect(t.q("[data-testid=ext-description]")?.textContent).toBe("<b>Tables</b> for your data.");
  expect(t.target.querySelector("b")).toBeNull();
  expect(t.sent("ext.add")).toEqual([]);
  // With a sandbox there is nothing to choose.
  expect(t.q("[data-testid=ext-unsandboxed]")).toBeNull();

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
  expect(t.q("[data-testid=ext-removed]")?.textContent?.trim()).toBe("CSV table removed. Undo");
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

it("without a sandbox an extension's page offers Run without the sandbox, with its risk", async () => {
  const { settings } = await import("../settings/panes.svelte");
  const t = show({ rows: [{ ...CSV, needs_sandbox: true }] });
  await settle();
  await t.click("[data-ext='acme.csv-table'] .open");
  const note = t.q("[data-testid=ext-needs-sandbox]");
  expect(note?.textContent?.replace(/\s+/g, " ").trim()).toBe(
    "Its programs run with your rights: they can read and change your files, .env included, and use the network. Or turn on the sandbox in Access.",
  );
  const choice = t.q<HTMLInputElement>("[data-testid=ext-unsandboxed]");
  expect(choice?.checked).toBe(false);
  await t.click("[data-testid=ext-unsandboxed]");
  expect(t.sent("ext.set_unsandboxed")).toEqual([{ id: CSV.id, on: true }]);
  t.setRows([{ ...CSV, needs_sandbox: true, unsandboxed: true }]);
  await settle();
  expect(t.q<HTMLInputElement>("[data-testid=ext-unsandboxed]")?.checked).toBe(true);
  await t.click("[data-testid=ext-needs-sandbox] button");
  expect(settings.pane).toBe("access");

  // With a sandbox there is nothing to choose.
  t.setRows([CSV]);
  await settle();
  expect(t.q("[data-testid=ext-needs-sandbox]")).toBeNull();
  expect(t.q("[data-testid=ext-unsandboxed]")).toBeNull();
});

it("the Add sheet offers Run without the sandbox, off until the person turns it on", async () => {
  const t = show({ rows: [], seen: { ...SEEN, needs_sandbox: true } });
  await settle();
  await t.click("[data-testid=ext-add-folder]");
  expect(t.q("[data-testid=ext-picked] [data-testid=ext-needs-sandbox]")).not.toBeNull();
  expect(t.q<HTMLInputElement>("[data-testid=ext-unsandboxed]")?.checked).toBe(false);
  await t.click("[data-testid=ext-unsandboxed]");
  await t.click("[data-testid=ext-add]");
  expect(t.sent("ext.add")).toEqual([{ folder: "/home/a/csv", hash: "ab12", unsandboxed: true }]);
});

it("a background command's risk is wider: it can reach any site", async () => {
  const background = { events: ["file.saved" as const], hosts: ["api.wakatime.com"] };
  const wide =
    "Its program runs with your rights: it can read and change your files, .env included, and reach any site. Or turn on the sandbox in Access.";
  const said = (t: ReturnType<typeof show>) =>
    t.q("[data-testid=ext-needs-sandbox]")?.textContent?.replace(/\s+/g, " ").trim();
  const page = show({ rows: [{ ...CSV, needs_sandbox: true, background }] });
  await settle();
  await page.click("[data-ext='acme.csv-table'] .open");
  expect(said(page)).toBe(wide);
  cleanup?.();
  const add = show({ rows: [], seen: { ...SEEN, needs_sandbox: true, background } });
  await settle();
  await add.click("[data-testid=ext-add-folder]");
  expect(said(add)).toBe(wide);
  cleanup?.();
  // With the sandbox on where it cannot hold a background command, it does
  // not send the person to turn it on.
  const held = show({ rows: [{ ...CSV, needs_sandbox: true, background }], sandbox: true });
  await settle();
  await held.click("[data-ext='acme.csv-table'] .open");
  expect(said(held)).toBe(
    "The sandbox can't hold background commands on this system yet. Its program runs with your rights: it can read and change your files, .env included, and reach any site.",
  );
  expect(held.q("[data-testid=ext-needs-sandbox] button")).toBeNull();
});

it("an extension's page is titled by Settings, one way back, and keeps the focus", async () => {
  const { settings } = await import("../settings/panes.svelte");
  const t = show();
  await settle();
  const row = t.q<HTMLButtonElement>("[data-ext='acme.csv-table'] .open");
  row?.focus();
  await t.click("[data-ext='acme.csv-table'] .open");
  expect(settings.sub?.title).toBe("CSV table");
  expect(settings.sub?.detail).toBe("1.2.0");
  // Settings draws the title and the way back; the page adds none.
  expect(t.q("[data-testid=ext-page]")).not.toBeNull();
  expect(t.target.querySelector("h3")).toBeNull();
  expect(t.target.querySelector(".back")).toBeNull();

  settings.sub?.back();
  await settle();
  expect(settings.sub).toBeNull();
  expect(t.q("[data-testid=ext-page]")).toBeNull();
  expect(document.activeElement).toBe(t.q("[data-ext='acme.csv-table'] .open"));
});

it("shows command lines in sentences as code, never as HTML", async () => {
  const said = ["It runs `tr a-z A-Z`.", "Then `<b>x</b>`."];
  const t = show({ rows: [{ ...CSV, sentences: said }] });
  await settle();
  const hint = t.q("[data-ext='acme.csv-table'] .hint");
  expect(hint?.querySelector("code")?.textContent).toBe("tr a-z A-Z");
  expect(hint?.textContent).toBe("It runs tr a-z A-Z.");
  await t.click("[data-ext='acme.csv-table'] .open");
  const codes = [...t.target.querySelectorAll("[data-testid=ext-sentences] code")].map((c) => c.textContent);
  expect(codes).toEqual(["tr a-z A-Z", "<b>x</b>"]);
  expect(t.target.querySelector("b")).toBeNull();
});

it("shows an extension's own description as plain text, never as code", async () => {
  const t = show({ rows: [{ ...CSV, sentences: [], description: "Uses `x` here." }] });
  await settle();
  const hint = t.q("[data-ext='acme.csv-table'] .hint");
  expect(hint?.querySelector("code")).toBeNull();
  expect(hint?.textContent).toBe("Uses `x` here.");
});

it("says a refusal as a sentence", async () => {
  const t = show({ rows: [], refuse: "the folder has no ovra-extension.json" });
  await settle();
  await t.click("[data-testid=ext-add-folder]");
  expect(t.q("[role=alert]")?.textContent).toBe("The folder has no ovra-extension.json.");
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

const FIELDS: ExtRow["settings"] = [
  { key: "sep", title: "Separator", type: "text", value: "," },
  { key: "rows", title: "Rows shown", type: "number", value: null },
  { key: "header", title: "First row is a header", type: "switch", value: false },
  { key: "quote", title: "Quote", type: "choice", choices: ["Double", "Single"], value: "Double" },
];

it("draws the settings form on the extension's page and keeps each value", async () => {
  const t = show({ rows: [{ ...CSV, settings: FIELDS }] });
  await settle();
  expect(t.q("[data-setting]")).toBeNull();
  await t.click("[data-ext='acme.csv-table'] .open");
  const field = <T extends HTMLElement>(key: string, control = "input") =>
    t.q<T>(`[data-setting='${key}'] ${control}`) as T;
  expect([...t.target.querySelectorAll("[data-setting] label")].map((l) => l.textContent)).toEqual([
    "Separator",
    "Rows shown",
    "First row is a header",
    "Quote",
  ]);
  expect(field<HTMLInputElement>("sep").value).toBe(",");
  expect(field<HTMLInputElement>("rows").value).toBe("");
  expect(field<HTMLInputElement>("header").checked).toBe(false);
  expect(field<HTMLSelectElement>("quote", "select").value).toBe("Double");

  const change = (el: HTMLInputElement | HTMLSelectElement, value: string) => {
    el.value = value;
    el.dispatchEvent(new Event("change", { bubbles: true }));
  };
  change(field("sep"), ";");
  change(field("rows"), "40");
  change(field("rows"), "");
  field<HTMLInputElement>("header").click();
  change(field("quote", "select"), "Single");
  await settle();
  expect(t.sent("ext.set_setting")).toEqual([
    { id: CSV.id, key: "sep", value: ";" },
    { id: CSV.id, key: "rows", value: 40 },
    { id: CSV.id, key: "header", value: true },
    { id: CSV.id, key: "quote", value: "Single" },
  ]);
});

it("says why a value was not kept and shows the kept one again", async () => {
  const t = show({ rows: [{ ...CSV, settings: FIELDS }], refuseSetting: '"Separator" does not take that value' });
  await settle();
  await t.click("[data-ext='acme.csv-table'] .open");
  const sep = t.q<HTMLInputElement>("[data-setting='sep'] input") as HTMLInputElement;
  sep.value = "x".repeat(2000);
  sep.dispatchEvent(new Event("change", { bubbles: true }));
  await settle();
  expect(t.q("[data-setting='sep'] [role=alert]")?.textContent).toBe('"Separator" does not take that value.');
  expect(sep.value).toBe(",");
});

it("before the setup check answers, the risk says neither where the sandbox stands nor to turn it on", async () => {
  const background = { events: ["file.saved" as const], hosts: ["api.wakatime.com"] };
  const t = show({ rows: [{ ...CSV, needs_sandbox: true, background }], unchecked: true });
  await settle();
  await t.click("[data-ext='acme.csv-table'] .open");
  expect(t.q("[data-testid=ext-needs-sandbox]")?.textContent?.replace(/\s+/g, " ").trim()).toBe(
    "Its program runs with your rights: it can read and change your files, .env included, and reach any site.",
  );
});
