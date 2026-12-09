import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import { Buffers } from "../editor/buffers.svelte";
import { Drafts } from "../editor/drafts.svelte";
import { FakeCore, MemoryStorage } from "../editor/fake-core";
import { OpenFiles, tabs } from "../editor/open-files.svelte";
import { registerCommand } from "../keys/commands";
import { formatShortcut, isApple, liveKeys } from "../keys/shortcut";
import type { CoreEvent, FileBody, Request } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import { languageServers } from "../lsp/servers.svelte";
import { closeContextMenu, contextMenu } from "../menu/context-menu.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { RENDER_ALL_BELOW } from "./lines";
import TestHost from "./TestHost.svelte";

// jsdom has no ResizeObserver, which `bind:clientHeight` uses; a 0 px viewport still renders the overscan rows.
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};

type Files = Record<string, FileBody>;

/** Serves fs.read_file and fs.list_dir from `files`; `emit` pushes core events. */
function fakeCore(files: Files, options: { failOpen?: boolean | Error } = {}) {
  const listeners = new Set<(event: CoreEvent) => void>();
  const reads: string[] = [];
  const urls: string[] = [];
  const transport: Transport = {
    call: ((request: Request) => {
      if (request.method === "open.url" || request.method === "open.external") {
        urls.push("url" in request.params ? request.params.url : `file:${request.params.path}`);
        if (!options.failOpen) return Promise.resolve({ type: "ok" });
        return Promise.reject(options.failOpen === true ? new Error("no opener") : options.failOpen);
      }
      if (request.method === "fs.list_dir") {
        const dir = request.params.path;
        const entries = Object.keys(files)
          .filter((p) =>
            dir === "" ? !p.includes("/") : p.startsWith(`${dir}/`) && !p.slice(dir.length + 1).includes("/"),
          )
          .map((p) => ({ name: p.slice(p.lastIndexOf("/") + 1), kind: "file" as const, ignored: false, git: null }));
        return Promise.resolve({ type: "fs.dir", data: { path: dir, entries } });
      }
      if (request.method !== "fs.read_file") return Promise.reject(new Error(`unexpected ${request.method}`));
      const { path } = request.params;
      reads.push(path);
      const body = files[path];
      if (!body) return Promise.reject(new CoreError({ code: "not_found", message: path }));
      return Promise.resolve({ type: "fs.file", data: { path, size: 1, mtime_ms: 1, body } });
    }) as Transport["call"],
    onEvent: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
  const emit = (event: CoreEvent) => {
    for (const listener of listeners) listener(event);
  };
  return { transport, reads, urls, emit, listeners };
}

async function settle() {
  flushSync();
  await new Promise((resolve) => setImmediate(resolve));
  flushSync();
}

let app: Record<string, unknown> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
});

function show(files: Files, path: string | null, options: { failOpen?: boolean | Error } = {}) {
  const core = fakeCore(files, options);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  if (path) workspace.openFile(path);
  const target = document.createElement("div");
  document.body.replaceChildren(target);
  app = mount(TestHost, { target, props: { transport: core.transport, workspace } });
  return { ...core, workspace, target };
}

describe("Viewer", () => {
  it("asks for a file when none is open", async () => {
    const { target, reads, workspace } = show({}, null);
    await settle();
    // The project's name heads the empty main area.
    expect(target.querySelector("[data-testid=start] h2")?.textContent).toBe("demo");
    expect(reads).toEqual([]);
    workspace.project = null;
    flushSync();
    expect(target.textContent).toContain("Open a project to see its files here.");
  });

  it("offers the next steps, with their keys, when no file is open", async () => {
    const ran: string[] = [];
    const off = [
      registerCommand({ id: "agents.new_session", title: "New task", run: () => void ran.push("task") }),
      registerCommand({
        id: "palette.go_to_file",
        title: "Go to file",
        keys: "Mod+P",
        run: () => void ran.push("file"),
      }),
      registerCommand({ id: "search.show", title: "Search", keys: "Mod+Shift+F", run: () => void ran.push("search") }),
    ];
    try {
      const { target } = show({}, null);
      await settle();
      const buttons = [...target.querySelectorAll<HTMLButtonElement>("[data-testid=start] button")];
      // Search and the terminal live on the rail: only the two first steps are here.
      expect(buttons.map((b) => b.querySelector(".label")?.textContent)).toEqual(["New task", "Find a file"]);
      expect(buttons[1]?.querySelector("kbd")?.textContent).toBe(formatShortcut(liveKeys("Mod+P", true), isApple()));
      expect(buttons[0]?.querySelector("kbd")).toBeNull();
      // Each step carries an icon, so the rows read as buttons before any hover.
      expect(buttons.every((b) => b.querySelector("svg.icon"))).toBe(true);
      for (const button of buttons) button.click();
      expect(ran).toEqual(["task", "file"]);
    } finally {
      for (const unregister of off) unregister();
    }
  });

  it("offers Find and Go to line in its menu, as the editor's menu does", async () => {
    const off = [
      registerCommand({ id: "editor.find", title: "Find in file", keys: "Mod+F", run: () => {} }),
      registerCommand({ id: "editor.go_to_line", title: "Go to line…", keys: "Ctrl+G", run: () => {} }),
    ];
    try {
      const { target } = show({ "a.txt": { kind: "text", text: "hi" } }, "a.txt");
      await settle();
      target
        .querySelector(".content")
        ?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
      const items = contextMenu.open?.entries.map((entry) => (entry === "separator" ? "-" : entry.label));
      // Copy path follows when the window has a clipboard, which another file may have given it.
      expect(items?.slice(0, 4)).toEqual(["Select all", "-", "Find", "Go to line"]);
    } finally {
      closeContextMenu(false);
      for (const unregister of off) unregister();
    }
  });

  it("shows plain text escaped", async () => {
    const { target } = show({ "a.txt": { kind: "text", text: "<b>hi</b>" } }, "a.txt");
    await settle();
    expect(target.querySelector("[data-testid=text-view]")?.textContent).toBe("<b>hi</b>");
    // The tab names a file at the top of the project: no path says it again.
    expect(target.querySelector(".path")?.textContent).toBe("");
    expect(target.querySelector("b")).toBeNull();
  });

  it("keeps Edit in the file's bar and answers typing with how to edit", async () => {
    const { target, workspace } = show({ "a.txt": { kind: "text", text: "hi" } }, "a.txt");
    await settle();
    const keys = formatShortcut(liveKeys("Alt+Mod+E", true), isApple());
    const edit = target.querySelector<HTMLButtonElement>(".bar .edit");
    // One word on the button, its key in the tooltip; opening elsewhere is an icon beside it.
    expect(edit?.textContent).toBe("Edit");
    expect(edit?.title).toBe(`Edit this file (${keys})`);
    expect(target.querySelector(".bar [aria-label='Open in default app']")).not.toBeNull();
    target.querySelector(".content")?.dispatchEvent(new KeyboardEvent("keydown", { key: "x", bubbles: true }));
    flushSync();
    expect(target.querySelector(".notice")?.textContent).toBe(
      `This is a read-only view. Press Edit (${keys}) to change this file.`,
    );
    edit?.click();
    await settle();
    expect(workspace.mode).toBe("edit");
  });

  it("shows images and reports missing files", async () => {
    const { target, workspace } = show({ "a.png": { kind: "binary", mime: "image/png", base64: "AAA=" } }, "a.png");
    await settle();
    const img = target.querySelector("img");
    expect(img?.getAttribute("src")).toBe("data:image/png;base64,AAA=");
    if (img) {
      Object.defineProperty(img, "naturalWidth", { value: 2 });
      Object.defineProperty(img, "naturalHeight", { value: 1 });
      img.dispatchEvent(new Event("load"));
    }
    flushSync();
    expect(img?.style.width).toBe("64px");
    expect(target.querySelector("figcaption")?.textContent).toBe("a.png, 2 × 1 pixels, shown 32× larger");
    expect(target.querySelector(".edit")).toBeNull();
    workspace.openFile("x.patch");
    await settle();
    expect(target.textContent).toContain("x.patch no longer exists.");
    expect(target.textContent).not.toContain("Open in default app");
    expect(target.querySelector("[aria-label='Open in default app']")).toBeNull();
    // A file that is not there cannot be edited: its tab offers Close tab instead.
    expect(target.querySelector(".edit")).toBeNull();
    expect(target.querySelector("[data-testid=close-missing]")?.textContent).toBe("Close tab");
  });

  it("selects only the file's text on Mod+A, not the whole window", async () => {
    const { target } = show({ "a.md": { kind: "text", text: "# A" } }, "a.md");
    await settle();
    const content = target.querySelector<HTMLElement>(".content");
    const mod = isApple() ? { metaKey: true } : { ctrlKey: true };
    const key = new KeyboardEvent("keydown", { code: "KeyA", key: "a", bubbles: true, cancelable: true, ...mod });
    content?.dispatchEvent(key);
    expect(key.defaultPrevented).toBe(true);
    const range = window.getSelection()?.getRangeAt(0);
    expect([range?.startContainer, range?.endContainer]).toEqual([content, content]);
  });

  it("closes the tab of a shown file that another app deleted", async () => {
    const files: Files = { "a.md": { kind: "text", text: "# A" }, "b.md": { kind: "text", text: "# B" } };
    const { target, workspace, emit } = show(files, null);
    const core = new FakeCore();
    const drafts = new Drafts(new MemoryStorage());
    const open = new OpenFiles(
      core,
      "p1",
      new Buffers({ transport: core, project: "p1", drafts, highlighter: () => null }),
    );
    tabs.current = open;
    try {
      for (const path of ["a.md", "b.md"]) {
        core.put(path, "text");
        workspace.openFile(path);
        await open.opened(path);
        open.makePermanent(path);
      }
      await settle();
      expect(target.querySelector(".edit")).not.toBeNull();
      delete files["b.md"];
      emit({ type: "fs.changed", data: { project: "p1", paths: ["b.md"] } });
      await settle();
      expect([open.files, workspace.openPath]).toEqual([["a.md"], "a.md"]);
      expect(target.textContent).not.toContain("no longer exists");
    } finally {
      tabs.current = null;
    }
  });

  it("renders a patch with a summary, line numbers and spoken change labels", async () => {
    const { target } = show(
      {
        "fix.diff": {
          kind: "text",
          text: "--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,2 @@\n+one\n+two\n--- a/old.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-gone\n",
        },
      },
      "fix.diff",
    );
    await settle();
    expect(target.querySelector("[data-testid=patch-summary]")?.textContent).toMatch(/2\s+files changed,\s+\+2\s+−1/);
    expect([...target.querySelectorAll(".line")].map((row) => row.textContent?.replace(/\s+/g, " ").trim())).toEqual([
      "1 + added line 1: one",
      "2 + added line 2: two",
      "1 - removed line 1: gone",
    ]);
    const header = target.querySelector<HTMLButtonElement>(".file button");
    expect(header?.getAttribute("aria-expanded")).toBe("true");
    header?.click();
    flushSync();
    expect(header?.getAttribute("aria-expanded")).toBe("false");
    expect(target.querySelectorAll(".line")).toHaveLength(1);
    [...target.querySelectorAll("button")].find((b) => b.textContent === "Expand all")?.click();
    flushSync();
    expect(target.querySelectorAll(".line")).toHaveLength(3);
  });

  it("gives every rendered row its position out of the whole file", async () => {
    const lines = Array.from({ length: 30_000 }, (_, i) => `line ${i}`);
    const { target } = show({ "big.txt": { kind: "text", text: lines.join("\n") } }, "big.txt");
    await settle();
    const table = target.querySelector("[data-testid=text-view]");
    expect(table?.getAttribute("role")).toBe("table");
    expect(table?.getAttribute("aria-rowcount")).toBe("30000");
    const rows = [...target.querySelectorAll("[role=row]")];
    expect(rows[0]?.getAttribute("aria-rowindex")).toBe("1");
    expect(rows[0]?.querySelector("[role=cell]")?.textContent).toBe("line 0");
  });

  it("walks through changes with n and p and announces each one", async () => {
    const text = [
      "--- a/a.txt",
      "+++ b/a.txt",
      "@@ -1,2 +1,2 @@",
      " keep",
      "-old",
      "+new",
      "--- a/b.txt",
      "+++ b/b.txt",
      "@@ -4 +4 @@",
      "-x",
      "+y",
    ].join("\n");
    const { target } = show({ "two.diff": { kind: "text", text } }, "two.diff");
    await settle();
    const region = target.querySelector<HTMLElement>("[data-testid=patch-view]");
    const status = () => target.querySelector(".lines [role=status]")?.textContent;
    const press = (code: string) => {
      region?.dispatchEvent(new KeyboardEvent("keydown", { code, bubbles: true }));
      flushSync();
    };
    press("KeyN");
    expect(status()).toBe("Change 1 of 2 in a.txt: removed line 2: old");
    expect(document.activeElement).toBe(region);
    expect(target.querySelector(".current")?.textContent).toContain("old");
    press("KeyN");
    expect(status()).toBe("Change 2 of 2 in b.txt: removed line 4: x");
    press("KeyN");
    expect(status()).toBe("No more changes.");
    press("KeyP");
    expect(status()).toBe("Change 1 of 2 in a.txt: removed line 2: old");
    target.querySelector<HTMLButtonElement>("button[aria-label='Next change']")?.click();
    flushSync();
    expect(status()).toBe("Change 2 of 2 in b.txt: removed line 4: x");
  });

  it("wraps a text file's long lines under their indentation, and asks for its language's server", async () => {
    const { target, transport } = show(
      { "A.swift": { kind: "text", text: "struct A {\n    let x = 1\n}" } },
      "A.swift",
    );
    await settle();
    const hangs = [...target.querySelectorAll<HTMLElement>(".text-line .text")].map((t) =>
      t.style.getPropertyValue("--hang"),
    );
    expect([target.querySelector(".viewport")?.classList.contains("whole"), hangs]).toEqual([
      true,
      ["2ch", "6ch", "2ch"],
    ]);
    expect(languageServers(transport).needed.has("swift")).toBe(true);
  });

  it("goes to a definition on Mod+click and from its menu once code navigation is on for the language", async () => {
    const { target, transport, workspace } = show(
      { "A.swift": { kind: "text", text: "struct A {\n    let x = B()\n}" } },
      "A.swift",
    );
    await settle();
    const asked: [string, { line: number; from: number }, string][] = [];
    const before = tabs.current;
    tabs.current = {
      lsp: {
        actionAt: async (path: string, spot: { line: number; from: number }, action: string) =>
          void asked.push([path, spot, action]),
      },
    } as unknown as OpenFiles;
    // The point lands in `B` on line 2 (its text node starts after the indentation and `l`).
    const line = [...target.querySelectorAll(".text-line .text")][1];
    const walker = line && document.createTreeWalker(line, NodeFilter.SHOW_TEXT);
    let node: Node | null | undefined = walker?.nextNode();
    while (node && !node.textContent?.includes("B")) node = walker?.nextNode();
    const offset = node?.textContent?.indexOf("B") ?? 0;
    document.caretPositionFromPoint = () => (node ? ({ offsetNode: node, offset } as CaretPosition) : null);
    const modClick = () =>
      target.querySelector(".content")?.dispatchEvent(
        new MouseEvent("click", {
          bubbles: true,
          cancelable: true,
          button: 0,
          metaKey: isApple(),
          ctrlKey: !isApple(),
        }),
      );
    try {
      // Off for the language: a click is only a click.
      modClick();
      await settle();
      expect([asked, workspace.mode]).toEqual([[], "view"]);
      const lsp = languageServers(transport);
      lsp.status = { trusted: true, sandbox: null, known: [] };
      lsp.on.add("swift");
      modClick();
      await settle();
      expect([asked, workspace.mode, workspace.reveal]).toEqual([
        [["A.swift", { line: 2, from: 12 }, "definition"]],
        "edit",
        { path: "A.swift", line: 2, from: 12, to: 12 },
      ]);
      workspace.mode = "view";
      flushSync();
      target
        .querySelector(".content")
        ?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
      const labels = contextMenu.open?.entries.map((e) => (e === "separator" ? "|" : e.label)) ?? [];
      expect(labels.slice(0, 3)).toEqual(["Go to definition", "Find references", "|"]);
      closeContextMenu(false);
    } finally {
      tabs.current = before;
      languageServers(transport).on.delete("swift");
      // @ts-expect-error jsdom has none; the test gave it one.
      delete document.caretPositionFromPoint;
    }
  });

  it("keeps a huge patch and a huge text file to a window of rows", async () => {
    // Past the render-all limit, lists are windowed; twice the limit is huge enough to show that.
    const count = 2 * RENDER_ALL_BELOW;
    const lines = Array.from({ length: count }, (_, i) => `+line ${i}`);
    const { target, workspace } = show(
      {
        "big.diff": {
          kind: "text",
          text: ["--- /dev/null", "+++ b/big.txt", `@@ -0,0 +1,${count} @@`, ...lines].join("\n"),
        },
        "big.txt": { kind: "text", text: lines.join("\n") },
      },
      "big.diff",
    );
    await settle();
    expect(target.querySelector("[data-testid=patch-summary]")?.textContent).toContain(`+${count}`);
    expect(target.querySelectorAll(".line").length).toBeLessThan(100);
    workspace.openFile("big.txt");
    await settle();
    expect(target.querySelectorAll(".text-line").length).toBeLessThan(100);
  });

  it("reloads when the open file changes on disk and stops listening when closed", async () => {
    const files: Files = { "a.txt": { kind: "text", text: "v1" } };
    const { target, emit, reads, workspace, listeners } = show(files, "a.txt");
    await settle();
    files["a.txt"] = { kind: "text", text: "v2" };
    emit({ type: "fs.changed", data: { project: "p1", paths: ["other.txt"] } });
    emit({ type: "fs.changed", data: { project: "p1", paths: ["a.txt"] } });
    await settle();
    expect(target.textContent).toContain("v2");
    expect(reads).toEqual(["a.txt", "a.txt"]);
    // The language-server status keeps its own listener for the transport.
    const watching = listeners.size;
    workspace.openPath = null;
    flushSync();
    expect(listeners.size).toBe(watching - 1);
  });

  it("renders markdown, follows project links and loads project images", async () => {
    const { target, workspace, reads, urls } = show(
      {
        "docs/a.md": { kind: "text", text: "# A\n\n[next](b.md) [web](https://example.com)\n\n![logo](img/logo.png)" },
        "docs/img/logo.png": { kind: "binary", mime: "image/png", base64: "AAA=" },
        "docs/b.md": { kind: "text", text: "# B" },
      },
      "docs/a.md",
    );
    await settle();
    expect(target.querySelector("h1")?.textContent).toBe("A");
    expect(target.querySelector("img")?.getAttribute("src")).toBe("data:image/png;base64,AAA=");
    const web = target.querySelector<HTMLAnchorElement>('a[href^="https"]');
    expect(web?.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }))).toBe(false);
    expect(workspace.openPath).toBe("docs/a.md");
    expect(urls).toEqual(["https://example.com"]);
    target.querySelector<HTMLAnchorElement>('a[href="b.md"]')?.click();
    await settle();
    expect(workspace.openPath).toBe("docs/b.md");
    expect(target.querySelector("h1")?.textContent).toBe("B");
    expect(reads).toEqual(["docs/a.md", "docs/img/logo.png", "docs/b.md"]);
  });

  it("gives binaries and large files their size and a way to open them elsewhere", async () => {
    const { target, workspace, urls } = show(
      { "a.bin": { kind: "binary", mime: "application/zip", base64: "" }, "big.txt": { kind: "too_large" } },
      "a.bin",
    );
    await settle();
    expect(target.textContent).toContain("Binary file (application/zip, 1 byte): not shown.");
    workspace.openFile("big.txt");
    await settle();
    expect(target.textContent).toContain("Too large to show (1 byte).");
    const buttons = [...target.querySelectorAll("button")].filter((b) => b.textContent === "Open in default app");
    expect(buttons).toHaveLength(1);
    buttons[0]?.click();
    await settle();
    expect(urls).toEqual(["file:big.txt"]);
    expect(target.querySelector("[role=status]")?.textContent).toBe("Opened big.txt in its default app.");
  });

  it("says why the core refused to open a file elsewhere", async () => {
    const message = "tools/setup.exe could run as a program";
    const { target } = show({ "tools/setup.exe": { kind: "too_large" } }, "tools/setup.exe", {
      failOpen: new CoreError({ code: "forbidden", message }),
    });
    await settle();
    [...target.querySelectorAll("button")].find((b) => b.textContent === "Open in default app")?.click();
    await settle();
    expect(target.querySelector("[role=status]")?.textContent).toBe(
      `Could not open tools/setup.exe in another app: ${message}.`,
    );
  });

  it("explains broken and failed links instead of opening them", async () => {
    const { target, workspace } = show(
      { "a.md": { kind: "text", text: "[gone](nope.md) [web](https://example.com) [mail](mailto:x@y.z)" } },
      "a.md",
      { failOpen: true },
    );
    await settle();
    const status = () => target.querySelector("[role=status]")?.textContent;
    target.querySelector<HTMLAnchorElement>('a[href="nope.md"]')?.click();
    await settle();
    expect(workspace.openPath).toBe("a.md");
    expect(status()).toBe("The link points to nope.md, which was not found.");
    target.querySelector<HTMLAnchorElement>('a[href^="https"]')?.click();
    await settle();
    expect(status()).toBe("Could not open https://example.com in a browser.");
  });

  it("keeps keyboard focus in the viewer after following a link", async () => {
    const { target, workspace } = show(
      { "a.md": { kind: "text", text: "[next](b.txt)" }, "b.txt": { kind: "text", text: "b" } },
      "a.md",
    );
    await settle();
    const link = target.querySelector<HTMLAnchorElement>("a");
    link?.focus();
    link?.click();
    await settle();
    await settle();
    expect(workspace.openPath).toBe("b.txt");
    expect(document.activeElement?.getAttribute("data-testid")).toBe("text-view");
  });
});
