import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { Project, Request, ResponseFor, SessionInfo } from "../lib/protocol";
import { registerPaletteCommands } from "../palette/commands";
import { FAKE_HOME, FakeCore } from "../tree/fake-core";
import SwitcherHarness from "./SwitcherHarness.svelte";
import { Workspace } from "./workspace.svelte";

// jsdom has no ResizeObserver, which the file tree's `bind:clientHeight` uses.
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};
HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) {
  this.open = true;
};

const project = (id: string, name: string): Project => ({
  id,
  name,
  root: `/work/${name}`,
  last_opened_ms: null,
  trusted: false,
});

/** The desktop window: the system's folder dialog picks `/work/picked`. */
class DesktopCore extends FakeCore {
  async pickFolder(): Promise<string | null> {
    return "/work/picked";
  }
}

/** A core where `empty` has an agent at work. */
class BusyCore extends FakeCore {
  async call<R extends Request>(request: R): Promise<ResponseFor<R>> {
    if (request.method === "agents.list") {
      const busy = request.params.project === "p2";
      const data = busy ? [{ id: "s1", project: "p2", status: { state: "working" }, title: "Fix" } as SessionInfo] : [];
      return { type: "agents.list", data } as ResponseFor<R>;
    }
    return super.call(request);
  }
}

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

async function mountSwitcher(
  core = new FakeCore(new Map([["", []]]), [project("p1", "demo-app"), project("p2", "empty")]),
) {
  const workspace = new Workspace();
  workspace.project = core.projects[0] ?? null;
  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(SwitcherHarness, {
    target,
    props: { ovra: { transport: core, workspace } },
  });
  const unregister = registerPaletteCommands(workspace);
  cleanup = () => {
    unregister();
    unmount(app);
  };
  await settle();
  const button = () => target.querySelector<HTMLButtonElement>("[data-testid=project-name]");
  const items = () => [...target.querySelectorAll<HTMLElement>("[role=menuitem]")];
  const key = (code: string) =>
    document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { code, bubbles: true, cancelable: true }));
  return { core, workspace, target, button, items, key };
}

describe("ProjectSwitcher", () => {
  it("is a menu button listing the other recent projects, a folder opener, This week and Close project", async () => {
    const { button, items, target } = await mountSwitcher();
    expect(button()?.textContent).toMatch(/^\s*demo-app\s*$/);
    expect(button()?.getAttribute("aria-haspopup")).toBe("menu");
    button()?.click();
    await settle();
    expect(button()?.getAttribute("aria-expanded")).toBe("true");
    expect(
      items().map((item) => item.getAttribute("aria-label") ?? item.textContent?.trim().replace(/\s+/g, " ")),
    ).toEqual(["empty", "Open a folder… Ctrl+O", "This week", "Close project"]);
    expect(target.querySelector("[role=group]")?.textContent).toContain("/work/empty");
    expect(document.activeElement).toBe(items()[0]);
  });

  it("puts the repository a project sits in before its name, in the bar and in the menu", async () => {
    const ios = { ...project("p1", "ios"), parent: "tgym" };
    const { button, items } = await mountSwitcher(
      new FakeCore(new Map([["", []]]), [ios, { ...project("p2", "web"), parent: "tgym" }]),
    );
    expect(button()?.textContent?.replace(/\s+/g, "")).toBe("tgym/ios");
    expect(button()?.getAttribute("aria-label")).toBe("Project tgym / ios, switch project");
    button()?.click();
    await settle();
    expect(items()[0]?.getAttribute("aria-label")).toBe("tgym / web");
  });

  it("shows the project's folder in the title bar's own tooltip, not the system one over the bar", async () => {
    const { button } = await mountSwitcher();
    expect(button()?.classList.contains("tip")).toBe(true);
    expect(button()?.dataset.tip).toBe("/work/demo-app");
    expect(button()?.hasAttribute("title")).toBe(false);
  });

  it("switches to a recent project and gives focus back to the button", async () => {
    const { workspace, button, items } = await mountSwitcher();
    workspace.openPath = "README.md";
    button()?.click();
    await settle();
    items()[0]?.click();
    await settle();
    expect(workspace.project?.id).toBe("p2");
    expect(workspace.openPath).toBeNull();
    expect(items()).toEqual([]);
    expect(document.activeElement).toBe(button());
  });

  it("keeps the menu open with the reason when a project does not open", async () => {
    const { core, workspace, button, items, target } = await mountSwitcher();
    button()?.click();
    await settle();
    core.projects.splice(1, 1); // removed meanwhile: projects.open answers not_found
    items()[0]?.click();
    await settle();
    expect(workspace.project?.id).toBe("p1");
    expect(target.querySelector("[role=menu] [role=alert]")?.textContent).toBe("Folder not found: /work/empty");
  });

  it("opens with the arrow keys, moves by first letter and closes on Escape", async () => {
    const { button, items, key } = await mountSwitcher();
    button()?.focus();
    key("ArrowUp");
    await settle();
    expect(document.activeElement).toBe(items()[3]);
    key("KeyO");
    expect(document.activeElement).toBe(items()[1]);
    key("Escape");
    flushSync();
    expect(items()).toEqual([]);
    expect(document.activeElement).toBe(button());
  });

  it("without a folder dialog, Open a folder… shows the folder browser and keeps the project until it opens", async () => {
    const core = new FakeCore(new Map([["", []]]), [project("p1", "demo-app"), project("p2", "empty")]);
    core.folders.set(FAKE_HOME, [{ name: "new", git: false }]);
    const { workspace, button, items } = await mountSwitcher(core);
    const browser = () => document.querySelector("[data-testid=folder-browser]");
    const press = (text: string) =>
      [...(browser()?.querySelectorAll("button") ?? [])].find((b) => b.textContent === text)?.click();
    button()?.click();
    await settle();
    items()[1]?.click();
    await settle();
    expect(browser()).not.toBeNull();
    expect(items()).toEqual([]);
    // Cancel goes back to the project as it was.
    press("Cancel");
    await settle();
    expect(browser()).toBeNull();
    expect(workspace.project?.id).toBe("p1");

    button()?.click();
    await settle();
    items()[1]?.click();
    await settle();
    browser()?.querySelector<HTMLElement>("[role=option]")?.click();
    flushSync();
    press("Open");
    await settle();
    expect(workspace.project?.root).toBe(`${FAKE_HOME}/new`);
    expect(browser()).toBeNull();
  });

  it("with a folder dialog, Open a folder… shows its shortcut and opens the picked folder", async () => {
    const core = new DesktopCore(new Map([["", []]]), [project("p1", "demo-app")]);
    const { workspace, button, items } = await mountSwitcher(core);
    button()?.click();
    await settle();
    // No other project: just the two actions.
    expect(items().map((item) => item.textContent?.trim().replace(/\s+/g, " "))).toEqual([
      "Open a folder… Ctrl+O",
      "This week",
      "Close project",
    ]);
    items()[0]?.click();
    await settle();
    expect(workspace.project?.root).toBe("/work/picked");
  });

  it("closes the project", async () => {
    const { workspace, button, items } = await mountSwitcher();
    button()?.click();
    await settle();
    items()[3]?.click();
    await settle();
    expect(workspace.project).toBeNull();
  });

  it("opens This week in the sheet", async () => {
    const { workspace, button, items } = await mountSwitcher();
    button()?.click();
    await settle();
    items()[2]?.click();
    await settle();
    expect(workspace.place.sheet).toEqual({ kind: "view", name: "week" });
    expect(items()).toEqual([]);
  });
});

describe("ProjectSwitcher and remote machines", () => {
  it("leads to Remote machines where the window registers the way there", async () => {
    const { registerMachineCommands } = await import("../machines/commands");
    const { settings } = await import("../settings/panes.svelte");
    const { settingsWindow } = await import("../settings/window.svelte");
    const off = registerMachineCommands();
    const core = new DesktopCore(new Map([["", []]]), [project("p1", "demo-app")]);
    const { button, items } = await mountSwitcher(core);
    button()?.click();
    await settle();
    const machines = items().find((item) => item.textContent?.includes("Open on a remote machine…"));
    machines?.click();
    await settle();
    expect([settings.pane, settingsWindow.open]).toEqual(["machines", true]);
    settingsWindow.close(false);
    off();
  });

  it("marks another project whose agent works, its word in a tooltip, and nothing beside a quiet one", async () => {
    const core = new BusyCore(new Map([["", []]]), [
      project("p1", "demo-app"),
      project("p2", "empty"),
      project("p3", "quiet"),
    ]);
    const { button, target } = await mountSwitcher(core);
    button()?.click();
    await settle();
    const states = [...target.querySelectorAll<HTMLElement>("[data-testid=project-state]")].map((s) => s.dataset.tip);
    expect(states).toEqual(["Working"]);
    expect(target.querySelector("[role=menuitem][aria-label='empty, Working']")).not.toBeNull();
  });
});
