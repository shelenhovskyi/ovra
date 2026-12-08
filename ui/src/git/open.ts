// Opening a file from Git. Git keeps no editor under or beside it in the side
// (code/CodeSheet.svelte): the file shows with the files instead. Over the
// whole window the editor stays beside Git, which stays.

import { showCode } from "../code/show";
import type { MainMode, Workspace } from "../shell/workspace.svelte";

export function openFromGit(workspace: Workspace, path: string, mode: MainMode = "view"): void {
  if (workspace.side.width !== "full") showCode(workspace, "files");
  workspace.openFile(path, mode);
}
