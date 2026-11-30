import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import FolderBrowser from "./FolderBrowser.svelte";
import { FAKE_HOME, FakeCore } from "./fake-core";
import { FolderOpener } from "./folder-opener.svelte";

HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) {
  this.open = true;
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

function mountBrowser(core = new FakeCore(), into: HTMLElement = document.body) {
  core.folders.set(FAKE_HOME, [
    { name: "app", git: true },
    { name: "notes", git: false },
  ]);
  core.folders.set(`${FAKE_HOME}/notes`, [{ name: "2026", git: false }]);
  core.folders.set("/home", [{ name: "ada", git: false }]);
  const opened: string[] = [];
  let closed = 0;
  const opener = new FolderOpener(core, (p) => opened.push(p.root));
  const target = into.appendChild(document.createElement("div"));
  const app = mount(FolderBrowser, { target, props: { transport: core, opener, onclose: () => closed++ } });
  cleanup = () => unmount(app);
  const dialog = () => document.querySelector("[data-testid=folder-browser]") as HTMLDialogElement;
  const list = () => dialog().querySelector<HTMLElement>("[role=listbox]");
  const names = () => [...dialog().querySelectorAll("[role=option] .name")].map((n) => n.textContent);
  const selected = () => dialog().querySelector("[aria-selected=true] .name")?.textContent ?? null;
  const target_ = () => dialog().querySelector(".target")?.textContent;
  const key = async (code: string) => {
    list()?.dispatchEvent(new KeyboardEvent("keydown", { code, bubbles: true }));
    await settle();
  };
  const button = (text: string) => [...dialog().querySelectorAll("button")].find((b) => b.textContent === text);
  return {
    core,
    target: dialog,
    dialog,
    opened,
    closed: () => closed,
    list,
    names,
    selected,
    opens: target_,
    key,
    button,
  };
}

describe("FolderBrowser", () => {
  it("starts in the home folder with the list focused, and Open opens the folder shown", async () => {
    const t = mountBrowser();
    await settle();
    expect(t.names()).toEqual(["app", "notes"]);
    expect(t.target().querySelector("[role=option] .tag")?.textContent).toBe("Git");
    expect(document.activeElement).toBe(t.list());
    expect(t.opens()).toBe(FAKE_HOME);
    t.button("Open")?.click();
    await settle();
    expect(t.opened).toEqual([FAKE_HOME]);
    expect(t.closed()).toBe(1);
  });

  it("keeps a path typed before the home folder's listing arrives", async () => {
    const t = mountBrowser();
    flushSync();
    const field = t.dialog().querySelector<HTMLInputElement>("#folder-browser-path");
    field?.focus();
    if (field) field.value = "/home";
    field?.dispatchEvent(new Event("input", { bubbles: true }));
    await settle();
    expect(t.names()).toEqual(["app", "notes"]);
    expect(field?.value).toBe("/home");
    expect(document.activeElement).toBe(field);
  });

  it("goes to a path typed and sent before the home folder's listing arrives", async () => {
    const t = mountBrowser();
    flushSync();
    const field = t.dialog().querySelector<HTMLInputElement>("#folder-browser-path");
    if (field) field.value = "/home";
    field?.dispatchEvent(new Event("input", { bubbles: true }));
    field?.form?.requestSubmit();
    await settle();
    expect(t.names()).toEqual(["ada"]);
    expect(document.activeElement).toBe(t.list());
  });

  it("moves with the keys: arrows select, right goes in, left goes up to the folder it came from", async () => {
    const t = mountBrowser();
    await settle();
    await t.key("ArrowDown");
    expect(t.selected()).toBe("app");
    expect(t.opens()).toBe(`${FAKE_HOME}/app`);
    await t.key("End");
    await t.key("ArrowRight");
    expect(t.names()).toEqual(["2026"]);
    expect(t.opens()).toBe(`${FAKE_HOME}/notes`);
    await t.key("ArrowLeft");
    expect(t.selected()).toBe("notes");
    await t.key("Backspace");
    expect(t.selected()).toBe("ada");
    await t.key("ArrowDown");
    await t.key("Enter");
    expect(t.opened).toEqual([FAKE_HOME]);
  });

  it("goes to a typed path and says when it is not there", async () => {
    const t = mountBrowser();
    await settle();
    const field = t.target().querySelector("input") as HTMLInputElement;
    expect(field.value).toBe(FAKE_HOME);
    field.value = "/nowhere";
    field.dispatchEvent(new Event("input"));
    t.target().querySelector<HTMLFormElement>("form")?.requestSubmit();
    await settle();
    expect(t.target().querySelector("[role=alert]")?.textContent).toBe("Folder not found: /nowhere");
    // The folder shown stays.
    expect(t.names()).toEqual(["app", "notes"]);
    field.value = `${FAKE_HOME}/notes`;
    field.dispatchEvent(new Event("input"));
    t.target().querySelector<HTMLFormElement>("form")?.requestSubmit();
    await settle();
    expect(t.names()).toEqual(["2026"]);
    expect(t.target().querySelector("[role=alert]")).toBeNull();
  });

  it("shows from the page's body even when the sidebar that opened it is hidden", async () => {
    const hidden = document.body.appendChild(document.createElement("div"));
    hidden.hidden = true;
    const t = mountBrowser(new FakeCore(), hidden);
    await settle();
    expect(t.dialog().parentElement).toBe(document.body);
    expect(t.dialog().open).toBe(true);
    expect(t.dialog().getAttribute("aria-modal")).toBe("true");
  });

  it("drops a listing that arrives after a later one", async () => {
    const core = new FakeCore();
    let release = () => {};
    const call = core.call.bind(core);
    core.call = (async (request: Parameters<typeof call>[0]) => {
      if (request.method === "projects.folders" && request.params.path === `${FAKE_HOME}/notes`)
        await new Promise<void>((resolve) => {
          release = resolve;
        });
      return call(request);
    }) as typeof core.call;
    const t = mountBrowser(core);
    await settle();
    await t.key("End");
    await t.key("ArrowRight");
    await t.key("ArrowLeft");
    expect(t.names()).toEqual(["ada"]);
    release();
    await settle();
    expect(t.names()).toEqual(["ada"]);
  });

  it("keeps a path typed while a folder's listing loads, and the field's focus", async () => {
    const core = new FakeCore();
    let release = () => {};
    const call = core.call.bind(core);
    core.call = (async (request: Parameters<typeof call>[0]) => {
      if (request.method === "projects.folders" && request.params.path === `${FAKE_HOME}/notes`)
        await new Promise<void>((resolve) => {
          release = resolve;
        });
      return call(request);
    }) as typeof core.call;
    const t = mountBrowser(core);
    await settle();
    await t.key("End");
    await t.key("ArrowRight");
    const field = t.dialog().querySelector<HTMLInputElement>("#folder-browser-path");
    field?.focus();
    if (field) field.value = "/home";
    field?.dispatchEvent(new Event("input", { bubbles: true }));
    release();
    await settle();
    expect(t.names()).toEqual(["2026"]);
    expect(field?.value).toBe("/home");
    expect(document.activeElement).toBe(field);
  });

  it("closes on Cancel without opening anything", async () => {
    const t = mountBrowser();
    await settle();
    t.button("Cancel")?.click();
    expect(t.closed()).toBe(1);
    expect(t.opened).toEqual([]);
  });
});
