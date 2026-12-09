// Folders and files the person opened Ovra with from outside its window
// (`app/src/launch.rs`): each folder opens as a project, as a typed path
// does, and a file then opens in it. The last one stays on screen.

import { showCode } from "../code/show";
import { modeOf } from "../editor/open-files.svelte";
import { announce } from "../kit/announce.svelte";
import type { OpenTarget, Transport } from "../lib/transport";
import type { Workspace } from "../shell/workspace.svelte";
import { FolderOpener } from "../tree/folder-opener.svelte";

export async function openFromOutside(
  transport: Transport,
  workspace: Workspace,
  targets: OpenTarget[],
): Promise<void> {
  const opener = new FolderOpener(transport, (project) => {
    workspace.openPath = null;
    workspace.mode = "view";
    workspace.project = project;
  });
  for (const target of targets) {
    if (!(await opener.open(target.folder))) {
      announce(opener.error ?? `Ovra could not open ${target.folder}.`);
      continue;
    }
    if (target.file) {
      showCode(workspace, "files");
      workspace.openFile(target.file, modeOf(target.file));
    }
  }
}
