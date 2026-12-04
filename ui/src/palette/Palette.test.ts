import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Buffers } from "../editor/buffers.svelte";
import { OpenFiles, tabs } from "../editor/open-files.svelte";
import { registerCommand } from "../keys/commands";
import type { Project, Request } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { settingsWindow } from "../settings/window.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { FakeCore } from "../tree/fake-core";
import { provideSearchExtras } from "./extras";
import { type PaletteMode, palette } from "./mode.svelte";
import PaletteHarness from "./PaletteHarness.svelte";
import { noteRecentFile } from "./recent-files.svelte";

const unused: Transport = {
  call: (() => Promise.reject(new Error("unused"))) as Transport["call"],
  onEvent: () => () => {},
};
const cleanups: (() => void)[] = [];
afterEach(() => {
  for (const cleanup of cleanups.splice(0)) cleanup();
});

async function open(
  mode: PaletteMode = "commands",
  transport: Transport = unused,
  project: Project | null = null,
  openPath: string | null = null,
): Promise<{ workspace: Workspace; target: HTMLElement; input: HTMLInputElement }> {
  const workspace = new Workspace();
  workspace.project = project;
  workspace.openPath = openPath;
  palette.mode = mode;
  workspace.paletteOpen = true;
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(PaletteHarness, { target, props: { ovra: { transport, workspace } } });
  cleanups.push(() => {
    unmount(app);
    target.remove();
  });
  flushSync();
  await new Promise((resolve) => setImmediate(resolve)); // let the entries load
  flushSync();
  const input = target.querySelector("input");
  if (!input) throw new Error("no input");
  return { workspace, target, input };
}

/** Types and waits for the ranking of the new query. */
async function type(input: HTMLInputElement, text: string): Promise<void> {
  input.value = text;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  await settle();
}

async function settle(): Promise<void> {
  await new Promise((resolve) => setImmediate(resolve));
  flushSync();
}

function key(input: HTMLInputElement, name: string): void {
  input.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true }));
  flushSync();
}

const titles = (target: HTMLElement) =>
  [...target.querySelectorAll("[role=option]")].map((li) => li.textContent?.replace(/\s+/g, " ").trim());
const selected = (target: HTMLElement) => target.querySelector("[aria-selected=true]")?.textContent?.trim();

describe("Palette", async () => {
  it("focuses the input, filters, highlights and shows shortcuts", async () => {
    cleanups.push(registerCommand({ id: "t.open", title: "Open file", keys: "Mod+O", run: () => {} }));
    cleanups.push(registerCommand({ id: "t.close", title: "Close editor", run: () => {} }));
    const { target, input } = await open();
    expect(document.activeElement).toBe(input);
    expect(titles(target)).toEqual(["Close editor", "Open file Ctrl+O"]);

    await type(input, "of");
    expect(titles(target)).toEqual(["Open file Ctrl+O"]);
    expect([...target.querySelectorAll("mark")].map((m) => m.textContent)).toEqual(["O", "f"]);

    await type(input, "zzz");
    expect(target.textContent).toContain("No matching commands");
  });

  it("moves the selection with arrows and runs the selection on Enter, closing first", async () => {
    const run = vi.fn();
    cleanups.push(registerCommand({ id: "t.a", title: "Alpha", run: () => {} }));
    cleanups.push(registerCommand({ id: "t.b", title: "Beta", run }));
    const { workspace, target, input } = await open();
    expect(selected(target)).toBe("Alpha");
    key(input, "ArrowDown");
    expect(selected(target)).toBe("Beta");
    key(input, "ArrowDown");
    expect(selected(target)).toBe("Alpha");
    key(input, "ArrowUp");
    key(input, "Enter");
    await vi.waitFor(() => expect(run).toHaveBeenCalledOnce());
    expect(workspace.paletteOpen).toBe(false);
  });

  it("moves with Ctrl+N/P and Ctrl+J/K by physical key, and by a page with PageDown/PageUp", async () => {
    for (const name of "ABCDEFGHIJKL") cleanups.push(registerCommand({ id: `t.${name}`, title: name, run: () => {} }));
    const { target, input } = await open();
    const ctrl = (code: string, key: string) => {
      input.dispatchEvent(new KeyboardEvent("keydown", { key, code, ctrlKey: true, bubbles: true, cancelable: true }));
      flushSync();
    };
    ctrl("KeyN", "n");
    expect(selected(target)).toBe("B");
    ctrl("KeyJ", "\u043e"); // Ukrainian layout
    expect(selected(target)).toBe("C");
    ctrl("KeyP", "p");
    ctrl("KeyK", "k");
    expect(selected(target)).toBe("A");
    key(input, "PageDown");
    expect(selected(target)).toBe("K");
    key(input, "PageDown");
    expect(selected(target)).toBe("L");
    key(input, "PageUp");
    expect(selected(target)).toBe("B");
  });

  it("closes on Escape and when focus leaves it", async () => {
    const first = await open();
    key(first.input, "Escape");
    expect(first.workspace.paletteOpen).toBe(false);

    const second = await open();
    second.input.dispatchEvent(new FocusEvent("focusout", { bubbles: true, relatedTarget: null }));
    flushSync();
    expect(second.workspace.paletteOpen).toBe(false);
  });

  it("runs a command on click", async () => {
    const run = vi.fn();
    cleanups.push(registerCommand({ id: "t.c", title: "Gamma", run }));
    const { target } = await open();
    (target.querySelector("[role=option]") as HTMLElement).click();
    await vi.waitFor(() => expect(run).toHaveBeenCalledOnce());
  });

  it("lists the files opened lately first, newest first, without the one shown", async () => {
    const paths = ["README.md", "src/lib.rs", "src/main.rs"];
    const core: Transport = {
      call: ((request: Request) =>
        request.method === "fs.list_files"
          ? Promise.resolve({ type: "fs.files", data: { paths, total: paths.length, version: 1 } })
          : Promise.reject(new Error(request.method))) as Transport["call"],
      onEvent: () => () => {},
    };
    for (const path of ["gone.rs", "src/lib.rs", "src/main.rs"]) noteRecentFile("files-recent", path);
    cleanups.push(() => localStorage.removeItem("ovra.palette.recent_files:files-recent"));
    const project = { id: "files-recent", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
    const rows = (target: HTMLElement) =>
      [...target.querySelectorAll("li")].map((li) => li.textContent?.replace(/\s+/g, " ").trim());
    const files = await open("files", core, project, "src/main.rs");
    expect(rows(files.target)).toEqual(["Recent", "src/lib.rs", "Files", "README.md", "src/main.rs"]);
    // Typing ranks every file as usual.
    await type(files.input, "rs");
    expect(rows(files.target)).toEqual(["src/lib.rs", "src/main.rs"]);
    key(files.input, "Escape");
    const recent = await open("recent", core, project, "src/main.rs");
    expect(recent.input.placeholder).toBe("Recent files in demo");
    expect(rows(recent.target)).toEqual(["src/lib.rs"]);
  });

  it("goes to a file of the open project and brings up the project's Code", async () => {
    const paths = ["README.md", "src/lib.rs", "src/main.rs"];
    const core: Transport = {
      call: ((request: Request) =>
        request.method === "fs.list_files"
          ? Promise.resolve({ type: "fs.files", data: { paths, total: paths.length, version: 1 } })
          : Promise.reject(new Error(request.method))) as Transport["call"],
      onEvent: () => () => {},
    };
    const project = { id: "files-1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
    const { workspace, target, input } = await open("files", core, project);
    expect(input.placeholder).toBe("Go to file in demo");
    await type(input, "srcmain");
    expect(titles(target)).toEqual(["src/main.rs"]);
    key(input, "Enter");
    expect([workspace.paletteOpen, palette.mode]).toEqual([false, "commands"]);
    await vi.waitFor(() => expect(workspace.openPath).toBe("src/main.rs"));
    expect(workspace.place.sheet?.kind).toBe("code");
  });

  it("goes to a line of a file, or of the shown one", async () => {
    const paths = ["README.md", "src/lib.rs", "src/main.rs"];
    const core: Transport = {
      call: ((request: Request) =>
        request.method === "fs.list_files"
          ? Promise.resolve({ type: "fs.files", data: { paths, total: paths.length, version: 1 } })
          : Promise.reject(new Error(request.method))) as Transport["call"],
      onEvent: () => () => {},
    };
    const project = { id: "files-line", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
    const first = await open("files", core, project, "README.md");
    await type(first.input, "srcmain:42:3");
    expect(titles(first.target)).toEqual(["src/main.rs Line 42, column 3"]);
    key(first.input, "Enter");
    await vi.waitFor(() => expect(first.workspace.reveal).toEqual({ path: "src/main.rs", line: 42, from: 2, to: 2 }));
    expect(first.workspace.mode).toBe("edit");

    const shown = await open("files", core, project, "src/lib.rs");
    await type(shown.input, ":7");
    expect(titles(shown.target)).toEqual(["src/lib.rs Line 7"]);
    key(shown.input, "Enter");
    await vi.waitFor(() => expect(shown.workspace.reveal).toEqual({ path: "src/lib.rs", line: 7, from: 0, to: 0 }));
  });

  it("keeps the tab of the previewed file picked again, and only that one", async () => {
    const paths = ["README.md", "src/main.rs"];
    const core: Transport = {
      call: ((request: Request) =>
        request.method === "fs.list_files"
          ? Promise.resolve({ type: "fs.files", data: { paths, total: paths.length, version: 1 } })
          : Promise.reject(new Error(request.method))) as Transport["call"],
      onEvent: () => () => {},
    };
    const files = new OpenFiles(unused, "files-keep", {} as Buffers);
    files.preview = "README.md";
    tabs.current = files;
    cleanups.push(() => {
      tabs.current = null;
    });
    const project = { id: "files-keep", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
    const first = await open("files", core, project);
    first.workspace.openPath = "README.md";
    await type(first.input, "srcmain");
    key(first.input, "Enter");
    await vi.waitFor(() => expect(first.workspace.openPath).toBe("src/main.rs"));
    expect(files.preview).toBe("README.md");
    // The first palette goes, as it does after a pick; the tabs stay.
    for (const cleanup of cleanups.splice(1)) cleanup();

    const again = await open("files", core, project);
    again.workspace.openPath = "README.md";
    await type(again.input, "readme");
    key(again.input, "Enter");
    await vi.waitFor(() => expect(files.preview).toBeNull());
  });

  it("closes Settings for a file picked over it, the open one too, and puts focus in the file", async () => {
    const paths = ["README.md"];
    const core: Transport = {
      call: ((request: Request) =>
        request.method === "fs.list_files"
          ? Promise.resolve({ type: "fs.files", data: { paths, total: paths.length, version: 1 } })
          : Promise.reject(new Error(request.method))) as Transport["call"],
      onEvent: () => () => {},
    };
    const panel = document.body.appendChild(document.createElement("div"));
    panel.id = "ovra-tabpanel";
    panel.tabIndex = -1;
    const heading = document.body.appendChild(document.createElement("h2"));
    heading.tabIndex = -1;
    cleanups.push(() => {
      settingsWindow.close(false);
      panel.remove();
      heading.remove();
    });
    heading.focus();
    settingsWindow.show();
    const project = { id: "files-view", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
    const { workspace, input } = await open("files", core, project);
    workspace.openPath = "README.md";
    await type(input, "readme");
    key(input, "Enter");
    await vi.waitFor(() => expect(document.activeElement).toBe(panel));
    expect(settingsWindow.open).toBe(false);
  });

  it("goes back to the start screen's first project when it closes with focus nowhere", async () => {
    const screen = document.body.appendChild(document.createElement("section"));
    screen.dataset.testid = "project-list";
    screen.innerHTML = "<ul><li><button>demo-app</button></li></ul>";
    cleanups.push(() => screen.remove());
    (document.activeElement as HTMLElement | null)?.blur();
    const { input } = await open("search");
    key(input, "Escape");
    await vi.waitFor(() => expect(document.activeElement?.textContent).toBe("demo-app"));
  });

  it("puts focus in the open file when it closes with focus nowhere in a project", async () => {
    const panel = document.body.appendChild(document.createElement("div"));
    panel.id = "ovra-tabpanel";
    panel.tabIndex = -1;
    cleanups.push(() => panel.remove());
    (document.activeElement as HTMLElement | null)?.blur();
    const project = { id: "p", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
    const { input } = await open("commands", unused, project);
    key(input, "Escape");
    await vi.waitFor(() => expect(document.activeElement).toBe(panel));
  });

  it("keeps editing and queues an Enter typed before the files load", async () => {
    const paths = ["src/main.rs", "docs/page-1.md", "docs/page-2.md"];
    let answer: (() => void) | undefined;
    const core: Transport = {
      call: (() =>
        new Promise<unknown>((resolve) => {
          answer = () => resolve({ type: "fs.files", data: { paths, total: paths.length, version: 1 } });
        })) as Transport["call"],
      onEvent: () => () => {},
    };
    const project = { id: "files-2", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
    const workspace = new Workspace();
    workspace.project = project;
    workspace.openFile("README.md", "edit");
    palette.mode = "files";
    workspace.paletteOpen = true;
    const target = document.createElement("div");
    document.body.append(target);
    const app = mount(PaletteHarness, { target, props: { ovra: { transport: core, workspace } } });
    cleanups.push(() => {
      unmount(app);
      target.remove();
    });
    flushSync();
    const input = target.querySelector("input") as HTMLInputElement;
    expect(target.textContent).toContain("Loading");

    input.value = "srcmain";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    key(input, "Enter");
    expect(workspace.paletteOpen).toBe(true);
    answer?.();
    await vi.waitFor(() => expect(workspace.openPath).toBe("src/main.rs"));
    expect([workspace.mode, workspace.paletteOpen]).toEqual(["edit", false]);
  });

  it("says how many matches are not shown", async () => {
    const paths = Array.from({ length: 55 }, (_, i) => `docs/page-${i}.md`);
    const core: Transport = {
      call: (() =>
        Promise.resolve({ type: "fs.files", data: { paths, total: paths.length, version: 1 } })) as Transport["call"],
      onEvent: () => () => {},
    };
    const project = { id: "files-3", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
    const { target, input } = await open("files", core, project);
    await type(input, "page");
    expect(target.textContent).toContain("Showing 50 of 55");
    expect(target.querySelector("[role=status]")?.textContent).toBe("55 results");
    await type(input, "page-54");
    expect(target.querySelector("[role=status]")?.textContent).toBe("1 result");
  });

  it("switches to another project", async () => {
    const projects = [
      { id: "a", name: "alpha", root: "/w/alpha", last_opened_ms: null, trusted: false },
      { id: "b", name: "beta", root: "/w/beta", last_opened_ms: null, trusted: false },
    ];
    const core = new FakeCore(undefined, projects);
    const { workspace, target, input } = await open("projects", core, projects[0]);
    workspace.openPath = "a.md";
    expect(titles(target)).toEqual(["alpha /w/alpha", "beta /w/beta", "Open a folder…"]);
    await type(input, "be");
    key(input, "Enter");
    await vi.waitFor(() => expect(workspace.project?.id).toBe("b"));
    expect(workspace.openPath).toBeNull();
  });

  it("ends the project list with Open a folder…, which runs Mod+O's folder command", async () => {
    const projects = [{ id: "a", name: "alpha", root: "/w/alpha", last_opened_ms: null, trusted: false }];
    const run = vi.fn();
    cleanups.push(registerCommand({ id: "tree.open_folder", title: "Open folder…", keys: "Mod+O", run }));
    const { workspace, input } = await open("projects", new FakeCore(undefined, projects), projects[0]);
    await type(input, "open a folder");
    key(input, "Enter");
    await vi.waitFor(() => expect(run).toHaveBeenCalledOnce());
    expect([workspace.project?.id, workspace.paletteOpen]).toEqual(["a", false]);
  });

  it("searches files and commands, suggests on an empty query and keeps commands after >", async () => {
    localStorage.clear();
    cleanups.push(registerCommand({ id: "needs.next", title: "What waits", category: "Go", run: () => {} }));
    cleanups.push(
      registerCommand({
        id: "network.toggle",
        title: "Network",
        category: "Settings",
        keywords: ["proxy"],
        run: () => {},
      }),
    );
    const paths = ["README.md", "net.md"];
    const core: Transport = {
      call: (() =>
        Promise.resolve({ type: "fs.files", data: { paths, total: paths.length, version: 1 } })) as Transport["call"],
      onEvent: () => () => {},
    };
    const project = { id: "search-1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
    const { target, input } = await open("search", core, project);
    expect(input.placeholder).toBe("Search files, or type > for commands");
    const rows = () => [...target.querySelectorAll("li")].map((li) => li.textContent?.replace(/\s+/g, " ").trim());
    expect(rows()).toEqual(["Suggested", "Go What waits"]);

    await type(input, "net");
    expect(rows()).toEqual(["Files", "net.md", "Commands", "Settings Network"]);
    await type(input, ">net");
    expect(rows()).toEqual(["Commands", "Settings Network"]);
    await type(input, "proxy");
    expect(rows()).toEqual(["Commands", "Settings Network"]);
    key(input, "Enter");
    expect(JSON.parse(localStorage.getItem("ovra.palette.recent") ?? "[]")).toEqual(["command:network.toggle"]);
  });

  it("finds the board's tasks and offers the typed text to an agent after every match", async () => {
    localStorage.clear();
    const asked: string[] = [];
    let opened = "";
    cleanups.push(
      provideSearchExtras({
        entries: () => [
          {
            id: "task:s1",
            label: "Fix login",
            detail: "Working",
            group: "Tasks",
            run: () => {
              opened = "s1";
            },
          },
          { id: "task:s2", label: "Pick the icons", detail: "Needs you", group: "Tasks", run: () => {} },
        ],
        forText: (text) => [
          { id: "ask:new", label: text, category: "New task", group: "Ask agent", run: () => void asked.push(text) },
        ],
      }),
    );
    const paths = ["login.ts"];
    const core: Transport = {
      call: (() =>
        Promise.resolve({ type: "fs.files", data: { paths, total: paths.length, version: 1 } })) as Transport["call"],
      onEvent: () => () => {},
    };
    const project = { id: "extras-1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
    const { target, input } = await open("search", core, project);
    const rows = () => [...target.querySelectorAll("li")].map((li) => li.textContent?.replace(/\s+/g, " ").trim());
    // An empty query leads with what needs the person; the heading says it once.
    expect(rows()).toEqual(["Needs you", "Pick the icons"]);

    await type(input, "login");
    expect(rows()).toEqual(["Tasks", "Fix login Working", "Files", "login.ts", "Ask agent", "New task login"]);
    key(input, "Enter");
    await settle();
    expect(opened).toBe("s1");

    const again = await open("search", core, project);
    await type(again.input, ">login");
    expect(titles(again.target)).toEqual([]);
    await type(again.input, "zzz qq");
    expect(titles(again.target)).toEqual(["New task zzz qq"]);
    key(again.input, "Enter");
    await settle();
    expect(asked).toEqual(["zzz qq"]);
    // The typed text is no place to come back to.
    expect(JSON.parse(localStorage.getItem("ovra.palette.recent") ?? "[]")).toEqual(["task:s1"]);
  });

  it("shows why the list could not load", async () => {
    const { target } = await open("projects");
    expect(target.textContent).toContain("unused");
  });
});
