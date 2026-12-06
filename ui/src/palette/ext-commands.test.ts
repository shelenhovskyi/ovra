import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Project, Request } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import { handleShowTerminal } from "../terminal/open-in";
import { palette } from "./mode.svelte";
import PaletteHarness from "./PaletteHarness.svelte";

const project: Project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
const LINE = 'cmake --build "my build"';
const cleanups: (() => void)[] = [];
afterEach(() => {
  for (const cleanup of cleanups.splice(0)) cleanup();
});

/** A core with one extension command; `run` answers `ext.run`. */
function core(run: () => unknown): { transport: Transport; calls: Request[] } {
  const calls: Request[] = [];
  const transport: Transport = {
    call: ((request: Request) => {
      calls.push(request);
      if (request.method === "ext.commands")
        return Promise.resolve({
          type: "ext.commands",
          data: [{ ext: "acme.cmake", index: 0, title: "CMake: Build", line: LINE }],
        });
      if (request.method === "ext.run") return Promise.resolve().then(run);
      return Promise.resolve({ type: "ok" });
    }) as Transport["call"],
    onEvent: () => () => {},
  };
  return { transport, calls };
}

async function open(transport: Transport, of: Project = project) {
  const workspace = new Workspace();
  workspace.project = of;
  palette.mode = "commands";
  workspace.paletteOpen = true;
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(PaletteHarness, { target, props: { ovra: { transport, workspace } } });
  cleanups.push(() => {
    unmount(app);
    target.remove();
  });
  flushSync();
  await vi.waitFor(() => expect(target.querySelector("[role=option]")).not.toBeNull());
  const input = target.querySelector("input") as HTMLInputElement;
  return { workspace, target, input };
}

function enter(input: HTMLInputElement): void {
  input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  flushSync();
}

describe("extension commands in the palette", () => {
  it("are titled with the extension's name and show their line as code", async () => {
    const { transport } = core(() => ({ type: "terminals.opened", data: { id: "t1" } }));
    const { target } = await open(transport);
    const row = target.querySelector("[role=option]");
    expect(row?.textContent?.replace(/\s+/g, " ").trim()).toBe(`CMake: Build ${LINE}`);
    expect(row?.querySelector("code")?.textContent).toBe(LINE);
  });

  it("open a new terminal in the side that runs the line, titled with it", async () => {
    const shown: unknown[] = [];
    cleanups.push(handleShowTerminal((...args) => shown.push(args) > 0));
    const { transport, calls } = core(() => ({ type: "terminals.opened", data: { id: "t1" } }));
    const { workspace, input } = await open(transport);
    enter(input);
    await vi.waitFor(() => expect(shown).toEqual([["t1", LINE, "p1"]]));
    expect(calls.find((c) => c.method === "ext.run")).toEqual({
      method: "ext.run",
      params: { project: "p1", ext: "acme.cmake", index: 0, line: LINE, size: { cols: 100, rows: 30 } },
    });
    expect(workspace.side).toMatchObject({ open: true, tab: "terminal", scope: "project" });
  });

  it("say in the palette why one did not run", async () => {
    const { transport } = core(() => {
      throw new CoreError({ code: "conflict", message: "that command changed since it was shown" });
    });
    const { target, input } = await open(transport);
    enter(input);
    await vi.waitFor(() => expect(target.textContent).toContain("That command changed since it was shown."));
  });

  it("are not asked for in an untrusted project", async () => {
    const { transport, calls } = core(() => ({}));
    const workspace = new Workspace();
    workspace.project = { ...project, trusted: false };
    palette.mode = "commands";
    workspace.paletteOpen = true;
    const target = document.createElement("div");
    document.body.append(target);
    const app = mount(PaletteHarness, { target, props: { ovra: { transport, workspace } } });
    cleanups.push(() => {
      unmount(app);
      target.remove();
    });
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
    expect(calls.some((c) => c.method === "ext.commands")).toBe(false);
  });
});
