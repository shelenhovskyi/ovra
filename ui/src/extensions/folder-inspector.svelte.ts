// Ovra's folder browser (tree/FolderBrowser.svelte) picks a folder by
// calling its opener's `open`. For "Add from folder…" the folder is read
// as an extension instead of opened as a project.

import type { Transport } from "../lib/transport";
import { FolderOpener } from "../tree/folder-opener.svelte";

export class FolderInspector extends FolderOpener {
  constructor(
    transport: Transport,
    private readonly chosen: (folder: string) => Promise<string | null>,
  ) {
    super(transport, () => {});
  }

  /** Reads `folder`; on a refusal its reason stays in the browser. */
  override async open(folder: string): Promise<boolean> {
    if (this.busy) return false;
    this.error = null;
    this.busy = true;
    try {
      this.error = await this.chosen(folder);
      return this.error === null;
    } finally {
      this.busy = false;
    }
  }
}
