import { describe, expect, it } from "vitest";
import { agentAsks } from "../agents/context.svelte";
import type { Transport } from "../lib/transport";
import type { MenuEntry, MenuItem } from "../menu/context-menu.svelte";
import { handleFindInFolder } from "../search/find-in";
import { handleOpenTerminalIn } from "../terminal/open-in";
import type { FileActions } from "./actions.svelte";
import { rowMenu, selectionMenu } from "./menu";

const fileHost = { transport: {} as Transport, project: "p1", fail: () => {} };
const actions = { clip: null, files: fileHost } as unknown as FileActions;

function item(entries: MenuEntry[], label: string): MenuItem | undefined {
  return entries.find((e): e is MenuItem => typeof e === "object" && e?.label === label);
}

const layout = (entries: MenuEntry[]) =>
  entries.filter(Boolean).map((e) => (e === "separator" ? "-" : (e as MenuItem).label));

describe("rowMenu", () => {
  it("keeps a folder's menu to 4 groups, with Paste only after a cut or copy", () => {
    const clipped = { clip: { paths: ["x"], cut: false }, files: fileHost } as unknown as FileActions;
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
      "Copy name",
      "Copy path",
      "Copy relative path",
      "-",
      "Duplicate",
      "Rename…",
      "-",
      "Move to Trash",
    ]);
    expect(layout(rowMenu(actions, { path: "a.ts", kind: "file" }))).not.toContain("Paste");
  });

  it("hands a file to other apps and offers git's steps by its state", () => {
    const plain = layout(rowMenu(actions, { path: "a.ts", kind: "file" }));
    expect(plain.slice(0, 2)).toEqual(["Open in default app", expect.any(String)]);
    expect(plain).not.toContain("Open with…"); // the app picker is the macOS app's
    expect(plain).not.toContain("Stage changes");
    const picker = { ...fileHost, transport: { filesOut: { pickApp: async () => null } } as unknown as Transport };
    const mac = { clip: null, files: picker } as unknown as FileActions;
    expect(layout(rowMenu(mac, { path: "a.ts", kind: "file" }))).toContain("Open with…");
    const untracked = layout(rowMenu(actions, { path: "out", kind: "dir", git: "untracked" }));
    expect(untracked).toContain("Add to .gitignore");
    expect(untracked).not.toContain("Stage changes"); // a folder is staged from the Git panel
    const changed = layout(rowMenu(actions, { path: "a.ts", kind: "file", git: "modified" }));
    expect(changed).toContain("Stage changes");
    expect(changed).not.toContain("Add to .gitignore");
    const ignored = layout(rowMenu(actions, { path: "x.log", kind: "file", git: "untracked", ignored: true }));
    expect(ignored).not.toContain("Add to .gitignore");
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
      files: fileHost,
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
