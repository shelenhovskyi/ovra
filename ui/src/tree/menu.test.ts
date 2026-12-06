import { describe, expect, it } from "vitest";
import { agentAsks } from "../agents/context.svelte";
import type { MenuEntry, MenuItem } from "../menu/context-menu.svelte";
import { handleFindInFolder } from "../search/find-in";
import { handleOpenTerminalIn } from "../terminal/open-in";
import type { FileActions } from "./actions.svelte";
import { rowMenu, selectionMenu } from "./menu";

const actions = { clip: null } as unknown as FileActions;

function item(entries: MenuEntry[], label: string): MenuItem | undefined {
  return entries.find((e): e is MenuItem => typeof e === "object" && e?.label === label);
}

const layout = (entries: MenuEntry[]) =>
  entries.filter(Boolean).map((e) => (e === "separator" ? "-" : (e as MenuItem).label));

describe("rowMenu", () => {
  it("keeps a folder's menu to 3 groups, with Paste only after a cut or copy", () => {
    const clipped = { clip: { paths: ["x"], cut: false } } as unknown as FileActions;
    const folder = rowMenu(clipped, { path: "src", kind: "dir" });
    expect(layout(folder)).toEqual([
      "New file…",
      "New folder…",
      "Find in folder…",
      expect.any(String), // Reveal in the OS file manager, named per OS
      "Open in terminal",
      "Add to task",
      "-",
      "Cut",
      "Copy",
      "Paste",
      "Copy path",
      "Copy relative path",
      "Duplicate",
      "Rename…",
      "-",
      "Move to Trash",
    ]);
    expect(layout(rowMenu(actions, { path: "a.ts", kind: "file" }))).not.toContain("Paste");
  });

  it("adds a row or the selection to the agent's task box, folders as folders", () => {
    agentAsks.waiting = [];
    item(rowMenu(actions, { path: "src", kind: "dir" }), "Add to task")?.run();
    item(
      selectionMenu(actions, ["a.ts", "lib"], (path) => path === "lib"),
      "Add to task",
    )?.run();
    expect(agentAsks.waiting).toEqual([
      { kind: "folder", path: "src" },
      { kind: "file", path: "a.ts" },
      { kind: "folder", path: "lib" },
    ]);
    agentAsks.waiting = [];
  });

  it("offers only the paths on a deleted file, which is gone from disk", () => {
    expect(layout(rowMenu(actions, { path: "a.ts", kind: "file", git: "deleted" }))).toEqual([
      "Copy path",
      "Copy relative path",
    ]);
  });

  it("copies the file, its path and its relative path as separate items, with VS Code's keys", () => {
    const copied: [string[], boolean][] = [];
    const files: string[][] = [];
    const spy = {
      clip: null,
      copy: (p: string[]) => void files.push(p),
      copyPaths: (p: string[], rel: boolean) => void copied.push([p, rel]),
    };
    const menu = rowMenu(spy as unknown as FileActions, { path: "a.ts", kind: "file" });
    item(menu, "Copy")?.run();
    item(menu, "Copy path")?.run();
    item(menu, "Copy relative path")?.run();
    expect(item(menu, "Copy path")?.keys).toBe("Alt+Mod+C");
    expect(item(menu, "Copy relative path")?.keys).toBe("Alt+Shift+Mod+C");
    expect(files).toEqual([["a.ts"]]);
    expect(copied).toEqual([
      [["a.ts"], false],
      [["a.ts"], true],
    ]);
  });

  it("opens a terminal in a folder or a file's folder, and finds in folders only", () => {
    const terminals: string[] = [];
    const searches: string[] = [];
    const stop = [
      handleOpenTerminalIn((cwd) => void terminals.push(cwd)),
      handleFindInFolder((include) => void searches.push(include)),
    ];
    const folder = rowMenu(actions, { path: "src/ui", kind: "dir" });
    const file = rowMenu(actions, { path: "src/ui/app.ts", kind: "file" });
    const top = rowMenu(actions, { path: "a.ts", kind: "file" });
    for (const entries of [folder, file, top]) item(entries, "Open in terminal")?.run();
    item(folder, "Find in folder…")?.run();
    for (const off of stop) off();

    expect(terminals).toEqual(["src/ui", "src/ui", ""]);
    expect(searches).toEqual(["src/ui/**"]);
    expect(item(file, "Find in folder…")).toBeUndefined();
  });
});
