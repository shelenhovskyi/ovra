import { flushSync, mount, tick, unmount } from "svelte";
import { describe, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { listCommands } from "../keys/commands";
import { announce } from "../kit/announce.svelte";
import type { Request } from "../lib/protocol";
import { FrameRouter, type Transport } from "../lib/transport";
import { sheetMemory } from "../sheet/memory.svelte";
import BoardShell from "./BoardShell.svelte";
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

/** The fake agent core, which also says who it is. */
function fakeCore(): FakeAgentCore {
  const core = new FakeAgentCore();
  const call = core.call.bind(core);
  core.call = ((request: Request) =>
    request.method === "info.get"
      ? Promise.resolve({ type: "info", data: { name: "ovra", version: "0.0.0", mode: "test" } })
      : call(request)) as Transport["call"];
  return core;
}

// The project's Code mounts with the window; jsdom has no ResizeObserver.
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
} as unknown as typeof ResizeObserver;

describe("BoardShell", () => {
  it("draws the top bar, the board and the live region, and offers the way back to the classic window", () => {
    const target = document.createElement("div");
    const app = mount(BoardShell, { target, props: { transport: fakeTransport() } });
    flushSync();
    expect(target.querySelector("[data-testid=top-bar]")).not.toBeNull();
    expect(target.querySelector("main[aria-label=Board]")).not.toBeNull();
    expect(listCommands().find((c) => c.id === "view.switch_window")?.title).toBe("Use the classic window");
    // The window's live region reads out what the board announces (the count, moved cards, Undo lines).
    announce("Needs you: 2.");
    flushSync();
    expect(target.querySelector(".announcer")?.textContent).toBe("Needs you: 2.");
    unmount(app);
    expect(listCommands().find((c) => c.id === "view.switch_window")).toBeUndefined();
  });

  it("lays a sheet over columns 2 and 3, hides the board on request, and closes on Escape back to the card", async () => {
    const target = document.createElement("div");
    document.body.append(target);
    localStorage.clear();
    const core = fakeCore();
    core.addSession("p1", "Fix it", { state: "working" });
    const workspace = new Workspace();
    const app = mount(BoardShell, { target, props: { transport: core, workspace } });
    flushSync();
    const board = target.querySelector<HTMLElement>("main[aria-label=Board]");
    if (!board) throw new Error("no board");
    workspace.project = { id: "p1", name: "demo", root: "/demo" } as Workspace["project"];
    // The board draws its three columns, with the working task's card in column 2.
    await vi.waitFor(() => expect(board.querySelector("[data-column=working] [data-card=s1]")).not.toBeNull());
    expect([...board.children].map((c) => c.getAttribute("data-column"))).toEqual(["needs", "working", "finished"]);
    const card = board.querySelector<HTMLElement>("[data-card=s1]");
    card?.focus();
    workspace.openSheet({ kind: "task", session: "s1", tab: "conversation" });
    flushSync();
    const place = target.querySelector<HTMLElement>(".sheet-place:not([hidden])");
    expect(place?.dataset.sheetKey).toBe("task:s1");
    expect([...board.children].map((c) => c.hasAttribute("inert"))).toEqual([false, true, true]);
    // The sheet takes the focus.
    expect(document.activeElement?.tagName).toBe("H2");

    const hide = [...target.querySelectorAll("button")].find((b) => b.textContent === "Hide board");
    hide?.click();
    flushSync();
    expect(place?.classList.contains("wide")).toBe(true);
    expect([...board.children].map((c) => c.hasAttribute("inert"))).toEqual([true, true, true]);
    expect(sheetMemory.of("task:s1").wide).toBe(true);
    sheetMemory.set("task:s1", { wide: false });
    flushSync();

    // Escape under something open over the sheet belongs to that thing.
    place?.setAttribute("inert", "");
    document.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape", cancelable: true }));
    expect(workspace.place.sheet).not.toBeNull();
    place?.removeAttribute("inert");
    document.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape", cancelable: true }));
    flushSync();
    await tick();
    expect(workspace.place.sheet).toBeNull();
    expect([...board.children].some((c) => c.hasAttribute("inert"))).toBe(false);
    expect(document.activeElement).toBe(card);

    // The Activity log is a sheet: the sheet's title, not a second one of the view's own.
    void listCommands()
      .find((c) => c.id === "audit.toggle")
      ?.run();
    flushSync();
    expect(workspace.place.sheet).toEqual({ kind: "view", name: "audit" });
    const view = target.querySelector(".sheet-place:not([hidden]) [data-testid=sheet]");
    expect(view?.querySelector("[data-testid=audit]")).not.toBeNull();
    expect([...(view?.querySelectorAll("h2") ?? [])].map((h) => h.textContent?.trim())).toEqual(["Activity log"]);
    void listCommands()
      .find((c) => c.id === "audit.toggle")
      ?.run();
    flushSync();
    expect(workspace.place.sheet).toBeNull();
    unmount(app);
    target.remove();
  });

  it("gives the whole window to a lost or refused connection, with one way on", async () => {
    const router = new FrameRouter(() => {}, "connecting");
    const target = document.createElement("div");
    const app = mount(BoardShell, { target, props: { transport: router } });
    flushSync();
    const line = () => target.querySelector("[role=alert] p")?.textContent?.trim();
    expect(line()).toBeUndefined();
    router.setStatus("closed");
    flushSync();
    expect(line()).toBe("Ovra cannot reach its core yet and keeps trying.");
    expect(target.querySelector<HTMLElement>(".places")?.inert).toBe(true);
    router.setStatus("open");
    router.setStatus("closed");
    flushSync();
    expect(line()).toBe("Ovra lost the connection to its core and keeps trying.");
    router.setStatus("refused");
    flushSync();
    expect(target.querySelector("[data-testid=window-refused]")).not.toBeNull();
    expect(target.querySelectorAll("[role=alert] button")).toHaveLength(1);
    unmount(app);
  });
});
