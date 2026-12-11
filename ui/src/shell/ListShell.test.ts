import { flushSync, mount, unmount } from "svelte";
import { describe, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { codeHost } from "../code/host.svelte";
import { quickBox } from "../coordinator/quick.svelte";
import { listCommands } from "../keys/commands";
import type { Request } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import ListShell from "./ListShell.svelte";
import { layout } from "./layout.svelte";
import { Workspace } from "./workspace.svelte";

/** A transport that answers info.get, no groups, and nothing else. */
function fakeTransport(): Transport {
  return {
    call: ((request: Request) =>
      request.method === "info.get"
        ? Promise.resolve({ type: "info", data: { name: "ovra", version: "0.0.0", mode: "test" } })
        : request.method === "projects.groups"
          ? Promise.resolve({ type: "projects.groups", data: [] })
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
  it("opens a project on the Coordinator, with the list and the centre, no side and no Board/Code switch", async () => {
    const target = document.createElement("div");
    document.body.append(target);
    const workspace = new Workspace();
    const app = mount(ListShell, { target, props: { transport: fakeTransport(), workspace } });
    workspace.openTask("s1");
    workspace.project = { id: "p1", name: "demo", root: "/demo" } as Workspace["project"];
    flushSync();
    // The list draws its rows once the groups are read.
    await new Promise((resolve) => setTimeout(resolve));
    flushSync();
    expect(workspace.selected).toBe("coordinator");
    expect(target.querySelector("nav[aria-label=Tasks] [aria-current=page]")?.textContent).toContain("Coordinator");
    expect(target.querySelector("main[data-testid=centre-place]")?.getAttribute("aria-label")).toBe("Coordinator");
    expect(target.querySelector("[data-testid=side]")).toBeNull();
    expect(target.querySelector("[data-testid=show-board]")).toBeNull();
    expect(listCommands().some((c) => c.id === "view.board_or_code")).toBe(false);
    expect(listCommands().some((c) => c.id === "view.switch_window")).toBe(false);
    unmount(app);
    target.remove();
  });

  it("lays Full over the window and steps back on Escape: Full, then Side, then closed", () => {
    const target = document.createElement("div");
    document.body.append(target);
    const workspace = new Workspace();
    const app = mount(ListShell, { target, props: { transport: fakeTransport(), workspace } });
    workspace.project = { id: "p1", name: "demo", root: "/demo" } as Workspace["project"];
    flushSync();
    workspace.openTask("s1");
    workspace.setSide({ open: true, width: "full" });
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

  it("puts a handle between the list and the centre and one beside the side, keeps what was dragged and resets on a double click", () => {
    localStorage.clear();
    const target = document.createElement("div");
    document.body.append(target);
    const workspace = new Workspace();
    const app = mount(ListShell, { target, props: { transport: fakeTransport(), workspace } });
    workspace.project = { id: "p1", name: "demo", root: "/demo" } as Workspace["project"];
    flushSync();
    const handle = (id: string) => target.querySelector<HTMLElement>(`[data-testid=${id}] [role=separator]`);
    const key = (el: HTMLElement | null, code: string) => {
      el?.dispatchEvent(new KeyboardEvent("keydown", { code, bubbles: true, cancelable: true }));
      flushSync();
    };
    expect(handle("list-handle")?.getAttribute("aria-label")).toBe("Resize the task list");
    // jsdom lays nothing out: the list measures 0 px, so a step right is still under the snap and folds it to its glyphs.
    key(handle("list-handle"), "ArrowRight");
    expect(JSON.parse(localStorage.getItem("ovra.split") ?? "{}")).toEqual({ list: "rail", side: null });
    expect(target.querySelector<HTMLElement>(".places")?.style.getPropertyValue("--list-w")).toBe("120px");
    expect(target.querySelector(".list .list")?.classList.contains("narrow")).toBe(true);
    // Folding glides: the column eases for one beat (FOLD_MS), not while the pointer just drags.
    expect(target.querySelector(".places")?.classList.contains("folding")).toBe(true);
    // End drags it out to its widest the room allows (its least here): the names come back.
    key(handle("list-handle"), "End");
    expect(JSON.parse(localStorage.getItem("ovra.split") ?? "{}")).toEqual({ list: 256, side: null });
    expect(target.querySelector(".list .list")?.classList.contains("narrow")).toBe(false);
    expect(target.querySelector<HTMLElement>(".places")?.style.getPropertyValue("--list-w")).toContain("256px");
    handle("list-handle")?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    flushSync();
    expect(localStorage.getItem("ovra.split")).toBeNull();
    // The side's handle shows while it sits beside the conversation, not while it lies over the window.
    expect(handle("side-handle")).toBeNull();
    workspace.setSide({ open: true, tab: "files" });
    flushSync();
    expect(handle("side-handle")?.getAttribute("aria-label")).toBe("Resize the side");
    workspace.setSide({ width: "full" });
    flushSync();
    expect(handle("side-handle")).toBeNull();
    unmount(app);
    target.remove();
  });

  it("gives the terminal one place: the side's Terminal tab, and back to what the side showed when it hides", async () => {
    const target = document.createElement("div");
    document.body.append(target);
    const workspace = new Workspace();
    const app = mount(ListShell, { target, props: { transport: fakeTransport(), workspace } });
    workspace.project = { id: "p1", name: "demo", root: "/demo" } as Workspace["project"];
    flushSync();
    await new Promise((resolve) => setTimeout(resolve));
    workspace.setSide({ open: true, tab: "files", scope: "project" });
    flushSync();
    const code = () => target.querySelector("[data-testid=code-sheet]");
    expect(code()?.classList.contains("terminal-view")).toBe(false);
    // Opened from anywhere (Ctrl+`): the side moves to its Terminal tab, which shows only the terminals.
    codeHost.terminalOpen = true;
    flushSync();
    expect([workspace.side.open, workspace.side.tab]).toEqual([true, "terminal"]);
    expect(code()?.classList.contains("terminal-view")).toBe(true);
    // Hidden there: the side shows Files again.
    codeHost.terminalOpen = false;
    flushSync();
    expect([workspace.side.open, workspace.side.tab]).toEqual([true, "files"]);
    expect(code()?.classList.contains("terminal-view")).toBe(false);
    // Leaving the Terminal tab hides the terminals (their shells keep running), so they are open only where they show.
    let hidden = 0;
    const hide = codeHost.hideTerminal;
    codeHost.hideTerminal = () => {
      hidden++;
    };
    workspace.setSide({ tab: "terminal" });
    codeHost.terminalOpen = true;
    flushSync();
    expect(codeHost.view).toBe("terminal");
    workspace.setSide({ tab: "files" });
    flushSync();
    expect([hidden, codeHost.view]).toEqual([1, "code"]);
    // A file opened while only the terminals show: the side goes to Files, where the editor is.
    workspace.setSide({ tab: "terminal" });
    flushSync();
    workspace.openPath = "README.md";
    flushSync();
    expect(workspace.side.tab).toBe("files");
    codeHost.hideTerminal = hide;
    codeHost.terminalOpen = false;
    unmount(app);
    target.remove();
  });

  it("hides a terminal drawer the project reopened while the side shows something else", async () => {
    localStorage.clear();
    const target = document.createElement("div");
    document.body.append(target);
    const workspace = new Workspace();
    const app = mount(ListShell, { target, props: { transport: fakeTransport(), workspace } });
    let hidden = 0;
    const hide = codeHost.hideTerminal;
    workspace.project = { id: "p1", name: "demo", root: "/demo" } as Workspace["project"];
    flushSync();
    codeHost.hideTerminal = () => {
      hidden++;
    };
    codeHost.terminalOpen = true;
    flushSync();
    expect(workspace.side.open).toBe(false);
    await new Promise((resolve) => setTimeout(resolve));
    expect(hidden).toBe(1);
    codeHost.hideTerminal = hide;
    codeHost.terminalOpen = false;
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
    // The project's Code: the side on the project's files (Search here), as wide as it was...
    workspace.openCoordinator();
    workspace.sidebar = "search";
    workspace.openSheet({ kind: "code" });
    flushSync();
    expect(workspace.place.sheet).toBeNull();
    expect(workspace.side).toMatchObject({ open: true, tab: "files", scope: "project", width: "side" });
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
    workspace.setSide({ open: true, width: "full", tab: "changes", scope: "task" });
    flushSync();
    expect(target.querySelector("[data-testid=side-over] .dock")).not.toBeNull();
    const keep = listCommands().find((c) => c.id === "review.keep");
    workspace.setSide({ width: "side" });
    flushSync();
    expect(listCommands().find((c) => c.id === "review.keep")).toBe(keep);
    unmount(app);
    target.remove();
  });

  it("hides the conversation from the top bar, and a list row then opens it beside the row until Esc", async () => {
    localStorage.removeItem("ovra.side");
    // A side dragged to a share earlier: with the conversation hidden it still fills the room.
    localStorage.setItem("ovra.split", JSON.stringify({ list: null, side: 0.3 }));
    const target = document.createElement("div");
    document.body.append(target);
    const workspace = new Workspace();
    const app = mount(ListShell, { target, props: { transport: fakeTransport(), workspace } });
    workspace.project = { id: "p1", name: "demo", root: "/demo" } as Workspace["project"];
    flushSync();
    await new Promise((resolve) => setTimeout(resolve));
    const button = (part: string) => target.querySelector<HTMLButtonElement>(`[data-testid=layout-${part}]`);
    expect([button("list"), button("centre"), button("side")].map((b) => b?.getAttribute("aria-pressed"))).toEqual([
      "true",
      "true",
      "false",
    ]);
    button("centre")?.click();
    flushSync();
    // The side opens beside the list and takes the conversation's room; the row looks chosen only with its panel.
    expect(workspace.side).toMatchObject({ open: true, width: "side" });
    expect(target.querySelector(".centre")?.classList.contains("no-main")).toBe(true);
    expect(target.querySelector(".centre")?.classList.contains("sized")).toBe(false);
    expect(target.querySelector(".places")?.classList.contains("quiet-pick")).toBe(true);
    target.querySelector<HTMLElement>('nav[aria-label=Tasks] [data-row="coordinator"]')?.click();
    flushSync();
    const panel = target.querySelector("[data-testid=row-panel]");
    expect(panel?.getAttribute("role")).toBe("dialog");
    expect(target.querySelector(".places")?.classList.contains("quiet-pick")).toBe(false);
    // One page: drawn in the panel, not under the side too.
    expect(target.querySelector("main[data-testid=centre-place]")?.childElementCount).toBe(0);
    expect(pressEscape().defaultPrevented).toBe(true);
    expect(target.querySelector("[data-testid=row-panel]")).toBeNull();
    // Mod+B hides the list; the side then lies over the whole window, which
    // measures the list and centre under it, so they keep their places.
    listCommands()
      .find((c) => c.id === "layout.list")
      ?.run();
    flushSync();
    expect(workspace.side.width).toBe("full");
    expect(target.querySelector(".places")?.classList.contains("no-list")).toBe(false);
    unmount(app);
    target.remove();
    layout.reset();
  });
});
