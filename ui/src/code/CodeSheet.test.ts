import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { listCommands } from "../keys/commands";
import type { Request } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import { codeHost } from "./host.svelte";
import { showCode } from "./show";
import TestHost from "./TestHost.svelte";

// jsdom has no ResizeObserver, which the tree and `bind:clientWidth` use.
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};

/** A core with two files and no git: enough for the panes to draw. */
const transport: Transport = {
  call: ((request: Request) => {
    if (request.method === "fs.list_dir") {
      const entries = request.params.path
        ? []
        : ["a.ts", "b.ts"].map((name) => ({ name, kind: "file" as const, ignored: false, git: null }));
      return Promise.resolve({ type: "fs.dir", data: { path: request.params.path, entries } });
    }
    if (request.method === "git.status") return Promise.resolve({ type: "git.no_repo" });
    return Promise.reject(new CoreError({ code: "not_found", message: request.method }));
  }) as Transport["call"],
  onEvent: () => () => {},
};

let app: Record<string, unknown> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
});

async function settle(): Promise<void> {
  for (let i = 0; i < 12; i++) {
    flushSync();
    await Promise.resolve();
  }
}

function project(): Workspace {
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  return workspace;
}

it("shows one pane at a time, the editor beside it, a changed file's diff in its place and a terminal drawer", async () => {
  const workspace = project();
  const target = document.createElement("div");
  document.body.replaceChildren(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  await settle();
  const $ = (selector: string) => target.querySelector<HTMLElement>(selector);
  const shown = () => [...target.querySelectorAll<HTMLElement>(".pane:not([hidden])")].map((pane) => pane.id);
  const selected = () => $("[role=tab][aria-selected=true]")?.textContent;

  expect(selected()).toBe("Files");
  expect(shown()).toEqual(["code-pane-files"]);
  expect(target.querySelector("[role=tree]")?.textContent).toContain("a.ts");

  // A tab press shows its pane, and opens the Code sheet where it was not open.
  $("#code-pane-tab-search")?.click();
  flushSync();
  expect(shown()).toEqual(["code-pane-search"]);
  expect(workspace.place.sheet).toEqual({ kind: "code" });
  // Arrows move along the tabs as a tab list does, and wrap. Git is the side's own Changes tab, not one of them.
  $("#code-pane-tab-search")?.dispatchEvent(
    new KeyboardEvent("keydown", { key: "ArrowRight", code: "ArrowRight", bubbles: true }),
  );
  flushSync();
  expect(selected()).toBe("Files");
  expect(document.activeElement?.id).toBe("code-pane-tab-files");
  expect($("#code-pane-tab-git")).toBeNull();
  // Git shows alone, with no tab row over it.
  workspace.sidebar = "git";
  flushSync();
  expect(shown()).toEqual(["code-pane-git"]);
  expect($(".side-head")?.hidden).toBe(true);
  workspace.sidebar = "files";
  flushSync();

  // Nothing open: the files fill the place, without the editor's empty welcome under them.
  expect($("#ovra-tabpanel")?.getAttribute("aria-label")).toBe("No file open");
  expect($("[data-testid=code-sheet]")?.classList.contains("bare")).toBe(true);
  // Over the whole window the files keep their column, so opening one moves no row.
  workspace.setSide({ width: "full" });
  flushSync();
  expect($("[data-testid=code-sheet]")?.classList.contains("bare")).toBe(false);
  workspace.setSide({ width: "side" });
  flushSync();
  // A changed file's diff takes the open file's place.
  workspace.gitDiff = { project: "p1", path: "a.ts", staged: false };
  flushSync();
  expect($("[data-testid=code-sheet]")?.classList.contains("bare")).toBe(false);
  expect($("#ovra-tabpanel")?.getAttribute("aria-label")).toBe("Diff of a.ts");
  expect($(".file")?.hidden).toBe(true);

  // Search in files from a task's sheet opens Code over it; closing goes back to the task.
  workspace.openSheet({ kind: "task", session: "s1", tab: "conversation" });
  await listCommands()
    .find((c) => c.id === "search.show")
    ?.run();
  expect(workspace.place.sheet).toEqual({ kind: "code" });
  expect(workspace.sidebar).toBe("search");
  workspace.closeSheet();
  expect(workspace.place.sheet).toEqual({ kind: "task", session: "s1", tab: "conversation" });

  // The footer's Terminal goes to the terminal's one place, the side's Terminal tab on the project; there the
  // Code shows only its terminals.
  const terminal = [...target.querySelectorAll<HTMLButtonElement>("[data-testid=code-footer] button")].find(
    (b) => b.textContent === "Terminal",
  );
  terminal?.click();
  flushSync();
  expect(workspace.side).toMatchObject({ open: true, tab: "terminal", scope: "project" });
  const sheet = $("[data-testid=code-sheet]");
  expect(sheet?.classList.contains("terminal-view")).toBe(false);
  codeHost.view = "terminal";
  flushSync();
  expect(sheet?.classList.contains("terminal-view")).toBe(true);
  codeHost.view = "code";
});

it("opens Code only for an open project, and not again over itself", () => {
  const workspace = new Workspace();
  showCode(workspace, "git");
  expect(workspace.sidebar).toBe("git");
  expect(workspace.place.sheet).toBeNull();

  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  workspace.openSheet({ kind: "task", session: "s1", tab: "review" });
  showCode(workspace);
  showCode(workspace, "files");
  // The task stays the way back: a second call did not put Code under Code.
  expect(workspace.back).toEqual({ kind: "task", session: "s1", tab: "review" });
  expect(workspace.sidebar).toBe("files");
});
