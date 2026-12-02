import { flushSync, mount, unmount } from "svelte";
import { describe, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { quickBox } from "../coordinator/quick.svelte";
import { listCommands } from "../keys/commands";
import type { Request } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import ListShell from "./ListShell.svelte";
import { Workspace } from "./workspace.svelte";

/** A transport that answers info.get and nothing else. */
function fakeTransport(): Transport {
  return {
    call: ((request: Request) =>
      request.method === "info.get"
        ? Promise.resolve({ type: "info", data: { name: "ovra", version: "0.0.0", mode: "test" } })
        : Promise.reject(new Error(`unexpected ${request.method}`))) as Transport["call"],
    onEvent: () => () => {},
  };
}

function pressEscape(): KeyboardEvent {
  const event = new KeyboardEvent("keydown", { code: "Escape", key: "Escape", bubbles: true, cancelable: true });
  document.body.dispatchEvent(event);
  flushSync();
  return event;
}

// jsdom has no ResizeObserver; the side and the project's Code (mounted with a project) measure with one.
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
} as unknown as typeof ResizeObserver;

describe("ListShell", () => {
  it("opens a project on the Coordinator, with the list and the centre, no side and no Board/Code switch", () => {
    const target = document.createElement("div");
    document.body.append(target);
    const workspace = new Workspace();
    const app = mount(ListShell, { target, props: { transport: fakeTransport(), workspace } });
    workspace.openTask("s1");
    workspace.project = { id: "p1", name: "demo", root: "/demo" } as Workspace["project"];
    flushSync();
    expect(workspace.selected).toBe("coordinator");
    expect(target.querySelector("nav[aria-label=Tasks] [aria-current=page]")?.textContent).toContain("Coordinator");
    expect(target.querySelector("main[data-testid=centre-place]")?.getAttribute("aria-label")).toBe("Coordinator");
    expect(target.querySelector("[data-testid=side]")).toBeNull();
    expect(target.querySelector("[data-testid=show-board]")).toBeNull();
    expect(listCommands().some((c) => c.id === "view.board_or_code")).toBe(false);
    expect(listCommands().find((c) => c.id === "view.switch_window")?.title).toBe("Use the classic window");
    unmount(app);
    target.remove();
  });

  it("lays Half over the centre and steps back on Escape: Half, then Side, then closed", () => {
    const target = document.createElement("div");
    document.body.append(target);
    const workspace = new Workspace();
    const app = mount(ListShell, { target, props: { transport: fakeTransport(), workspace } });
    workspace.project = { id: "p1", name: "demo", root: "/demo" } as Workspace["project"];
    flushSync();
    workspace.openTask("s1");
    workspace.setSide({ open: true, width: "half" });
    flushSync();
    expect(target.querySelector("main[data-testid=centre-place]")?.getAttribute("aria-label")).toBe("Task");
    // The task's own centre (track CT) fills the slot.
    expect(target.querySelector("main[data-testid=centre-place] [data-testid=centre]")).not.toBeNull();
    expect(target.querySelector("[data-testid=side-over]")).not.toBeNull();
    // The "Tell the Coordinator" box is the innermost: Escape closes it before the side.
    quickBox.show();
    expect(pressEscape().defaultPrevented).toBe(true);
    expect(quickBox.open).toBe(false);
    expect(target.querySelector("[data-testid=side-over]")).not.toBeNull();
    expect(pressEscape().defaultPrevented).toBe(true);
    expect(target.querySelector("[data-testid=side-over]")).toBeNull();
    expect(target.querySelector("[data-testid=side]")).not.toBeNull();
    expect(pressEscape().defaultPrevented).toBe(true);
    expect(target.querySelector("[data-testid=side]")).toBeNull();
    // Nothing left to close: Escape goes on to whoever else listens.
    expect(pressEscape().defaultPrevented).toBe(false);
    unmount(app);
    target.remove();
  });

  it("shows what the shared areas open as sheets in its own places", () => {
    const target = document.createElement("div");
    document.body.append(target);
    const workspace = new Workspace();
    const app = mount(ListShell, { target, props: { transport: fakeTransport(), workspace } });
    workspace.project = { id: "p1", name: "demo", root: "/demo" } as Workspace["project"];
    flushSync();
    expect(listCommands().some((c) => c.id === "agents.history")).toBe(true);
    expect(listCommands().some((c) => c.id === "catalog.toggle")).toBe(true);
    // A task's review: the task in the centre, its side on Changes.
    workspace.openSheet({ kind: "task", session: "s2", tab: "review" });
    flushSync();
    expect([workspace.place.sheet, workspace.selected, workspace.side.open, workspace.side.tab]).toEqual([
      null,
      "s2",
      true,
      "changes",
    ]);
    // The project's Code: the side over the whole window, on the project's files (Search here)...
    workspace.openCoordinator();
    workspace.sidebar = "search";
    workspace.openSheet({ kind: "code" });
    flushSync();
    expect(workspace.place.sheet).toBeNull();
    expect(workspace.side).toMatchObject({ open: true, tab: "files", scope: "project", width: "full" });
    // ...or on its changes for Git.
    workspace.sidebar = "git";
    workspace.openSheet({ kind: "code" });
    flushSync();
    expect(workspace.side.tab).toBe("changes");
    unmount(app);
    target.remove();
  });

  it("shows the agent browser over the centre until hidden, or until the person goes to another task", () => {
    const target = document.createElement("div");
    document.body.append(target);
    const workspace = new Workspace();
    const app = mount(ListShell, { target, props: { transport: fakeTransport(), workspace } });
    workspace.project = { id: "p1", name: "demo", root: "/demo" } as Workspace["project"];
    flushSync();
    const browser = () => target.querySelector("main[data-testid=centre-place] [data-testid=browser]");
    const toggle = listCommands().find((c) => c.id === "browser.toggle");
    expect(toggle?.title).toBe("Agent browser");
    toggle?.run();
    flushSync();
    expect(browser()).not.toBeNull();
    workspace.openTask("s1");
    flushSync();
    expect(browser()).toBeNull();
    toggle?.run();
    flushSync();
    expect(browser()).not.toBeNull();
    toggle?.run();
    flushSync();
    expect(browser()).toBeNull();
    unmount(app);
    target.remove();
  });

  it("shows the servers that run, with Output and Stop, under the Servers sheet's definitions", () => {
    const target = document.createElement("div");
    document.body.append(target);
    const workspace = new Workspace();
    const app = mount(ListShell, { target, props: { transport: fakeTransport(), workspace } });
    workspace.project = { id: "p1", name: "demo", root: "/demo" } as Workspace["project"];
    flushSync();
    listCommands()
      .find((c) => c.id === "servers.toggle")
      ?.run();
    flushSync();
    const running = target.querySelector<HTMLElement>("main[data-testid=centre-place] [data-testid=servers]");
    expect(running?.hidden).toBe(false);
    expect(running?.querySelector("h2")?.textContent).toBe("Started");
    expect(running?.querySelector("[aria-label='Hide servers']")).toBeNull();
    unmount(app);
    target.remove();
  });

  it("keeps Mod+Shift+K with the dock's decision bar when the widened side's copy goes", async () => {
    const core = new FakeAgentCore();
    const task = core.addSession("p1", "Fix the typo", { state: "idle" });
    const target = document.createElement("div");
    document.body.append(target);
    const workspace = new Workspace();
    const app = mount(ListShell, { target, props: { transport: core, workspace } });
    workspace.project = { id: "p1", name: "demo", root: "/demo" } as Workspace["project"];
    flushSync();
    await new Promise((resolve) => setTimeout(resolve));
    workspace.openTask(task.id);
    workspace.setSide({ open: true, width: "half", tab: "changes", scope: "task" });
    flushSync();
    expect(target.querySelector("[data-testid=side-over] .dock")).not.toBeNull();
    const keep = listCommands().find((c) => c.id === "review.keep");
    workspace.setSide({ width: "side" });
    flushSync();
    expect(listCommands().find((c) => c.id === "review.keep")).toBe(keep);
    unmount(app);
    target.remove();
  });
});
