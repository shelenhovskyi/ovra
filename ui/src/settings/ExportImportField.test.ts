import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import type { Imported, Project, Request } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import ExportImportField from "./ExportImportField.svelte";
import { applyUi, readUi } from "./export-import";

let cleanup: (() => void)[] = [];

afterEach(() => {
  for (const off of cleanup) off();
  cleanup = [];
  localStorage.clear();
});

const app: Project = { id: "p2", name: "app", root: "/old/app", last_opened_ms: null, trusted: false };

function show(desktop: Partial<Transport>, calls: Request[], imported?: Imported): HTMLElement {
  const transport = {
    call: (request: Request) => {
      calls.push(request);
      switch (request.method) {
        case "info.export":
          return Promise.resolve({ type: "info.exported", data: { name: "ovra-2026-12-10.ovra" } });
        case "info.receive_import":
          return Promise.resolve({ type: "info.import_ready", data: { name: "received-1.ovra" } });
        case "info.import":
          return Promise.resolve({ type: "info.imported", data: imported });
        default:
          return Promise.resolve({ type: "ok" });
      }
    },
    onEvent: () => () => {},
    ...desktop,
  } as unknown as Transport;
  const target = document.createElement("div");
  document.body.append(target);
  const field = mount(ExportImportField, { target, props: { transport } });
  cleanup.push(() => {
    unmount(field);
    target.remove();
  });
  return target;
}

async function settle(): Promise<void> {
  flushSync();
  await new Promise((resolve) => setImmediate(resolve));
  flushSync();
}

function button(target: HTMLElement, text: string): HTMLButtonElement {
  const found = [...target.querySelectorAll("button")].find((b) => b.textContent === text);
  if (!found) throw new Error(`no ${text}`);
  return found;
}

it("exports the window's own preferences and saves where the person picks", async () => {
  localStorage.setItem("ovra.look", '{"theme":"dark"}');
  localStorage.setItem("other", "x");
  const calls: Request[] = [];
  const saved: string[] = [];
  const target = show(
    {
      saveExport: (name: string) => {
        saved.push(name);
        return Promise.resolve("/Users/me/ovra.ovra");
      },
    },
    calls,
  );
  button(target, "Export all…").click();
  await settle();
  expect(calls).toEqual([{ method: "info.export", params: { ui: { "ovra.look": '{"theme":"dark"}' } } }]);
  expect(saved).toEqual(["ovra-2026-12-10.ovra"]);
  expect(target.textContent).toContain("Saved to /Users/me/ovra.ovra. Keys, task copies and project files");
});

it("shows the exports folder where there is no Save dialog", async () => {
  const calls: Request[] = [];
  const target = show({}, calls);
  button(target, "Export all…").click();
  await settle();
  expect(calls.map((c) => c.method)).toEqual(["info.export", "info.show_exports"]);
  expect(target.textContent).toContain("in the exports folder");
});

it("asks once, imports, and locates a project whose folder is elsewhere", async () => {
  localStorage.setItem("ovra.look", "mine");
  const calls: Request[] = [];
  const target = show(
    {
      pickImport: () => Promise.resolve({ name: "picked-1.ovra", file: "ovra-2026-12-01.ovra" }),
      pickFolder: () => Promise.resolve("/new/app"),
    },
    calls,
    { added: [app], missing: [app.id], ui: { "ovra.look": "theirs" } },
  );
  button(target, "Import…").click();
  await settle();
  expect(target.querySelector("[data-testid=import-ask]")?.textContent).toContain("Import ovra-2026-12-01.ovra?");
  expect(calls).toEqual([]);
  button(target, "Import").click();
  await settle();
  expect(calls).toEqual([{ method: "info.import", params: { name: "picked-1.ovra" } }]);
  expect(target.querySelector("[data-testid=import-ask]")).toBeNull();
  expect(target.textContent).toContain("Added 1 project with their settings.");
  // What is here wins.
  expect(localStorage.getItem("ovra.look")).toBe("mine");
  button(target, "Locate…").click();
  await settle();
  expect(calls.at(-1)).toEqual({ method: "projects.relocate", params: { id: "p2", root: "/new/app" } });
  expect(target.querySelector("[data-testid=import-missing]")).toBeNull();
});

it("sends a file chosen in the page where there is no Open dialog", async () => {
  const calls: Request[] = [];
  const target = show({}, calls);
  const input = target.querySelector<HTMLInputElement>("input[type=file]");
  if (!input) throw new Error("no file input");
  const file = new File([new Uint8Array([1, 2, 3])], "ovra-2026-12-01.ovra");
  Object.defineProperty(input, "files", { value: [file] });
  input.dispatchEvent(new Event("change", { bubbles: true }));
  await vi.waitFor(() => expect(target.querySelector("[data-testid=import-ask]")).not.toBeNull());
  expect(calls).toEqual([{ method: "info.receive_import", params: { data: "AQID" } }]);
  button(target, "Cancel").click();
  flushSync();
  expect(target.querySelector("[data-testid=import-ask]")).toBeNull();
});

it("sets only the preferences not set here", () => {
  localStorage.setItem("ovra.keys.prefs", "mine");
  expect(applyUi(localStorage, { "ovra.keys.prefs": "theirs", "ovra.look": "dark", stray: "x" })).toBe(1);
  expect(readUi(localStorage)).toEqual({ "ovra.keys.prefs": "mine", "ovra.look": "dark" });
});
