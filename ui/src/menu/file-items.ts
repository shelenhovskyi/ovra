// Menu items every file menu shares (the Files tree, the Git panel's rows):
// hand the file to another app, show it in the file manager, copy its name,
// keep git from tracking it. Each surface adds its own (Show diff, Rename…)
// around these, in the order docs/design/components.md gives: open and find
// first, then change, copy, and what deletes last.

import { CoreError, type Transport } from "../lib/transport";
import { isPage } from "../task/pages";
import type { MenuItem } from "./context-menu.svelte";

/** What the items act on: a project, the transport, and where a failure is said. */
export type FileHost = {
  transport: Transport;
  project: string;
  /** Says why something failed, in the surface's own notice. */
  fail: (message: string) => void;
};

const baseName = (path: string) => path.slice(path.lastIndexOf("/") + 1);

/** The core's or the app's words when they refused, else `fallback`. */
function why(err: unknown, fallback: string): string {
  if (err instanceof CoreError) return `${fallback}: ${err.error.message}`;
  return err instanceof Error && err.message !== "" ? `${fallback}: ${err.message}` : fallback;
}

/** Opens `path` in the system's default app for its type (`open.default`). */
export async function openInDefaultApp(host: FileHost, path: string): Promise<void> {
  try {
    await host.transport.call({ method: "open.default", params: { project: host.project, path } });
  } catch (err) {
    host.fail(why(err, `Could not open ${baseName(path)}`));
  }
}

/** Asks for an app with the system's dialog, then opens `path` in it; nothing when the person cancels. */
export async function openWithApp(host: FileHost, path: string): Promise<void> {
  const pick = host.transport.filesOut?.pickApp;
  if (!pick) return;
  try {
    const app = await pick();
    if (app === null) return;
    await host.transport.call({ method: "open.with", params: { project: host.project, path, app } });
  } catch (err) {
    host.fail(why(err, `Could not open ${baseName(path)}`));
  }
}

/** Open in default app, and Open with… where the app can ask for an app (macOS). */
export function openElsewhereItems(host: FileHost, path: string): MenuItem[] {
  const items: MenuItem[] = [{ label: "Open in default app", run: () => openInDefaultApp(host, path) }];
  if (host.transport.filesOut?.pickApp) items.push({ label: "Open with…", run: () => openWithApp(host, path) });
  return items;
}

let previewer: ((path: string) => void) | null = null;

/** Called by the side, which shows a project page in its Preview; returns a function that stops handling. */
export function handleOpenInPreview(next: (path: string) => void): () => void {
  previewer = next;
  return () => {
    if (previewer === next) previewer = null;
  };
}

/** Open in Preview for an .html page, while something can show it; else nothing. */
export function previewItem(path: string): MenuItem | null {
  const open = previewer;
  return open && isPage(path) ? { label: "Open in Preview", run: () => open(path) } : null;
}

/** Shows `path` in Finder (or the system's file manager); `label` is the platform's name for it. */
export function revealItem(host: FileHost, path: string, label: string): MenuItem {
  return {
    label,
    run: async () => {
      try {
        await host.transport.call({ method: "open.reveal", params: { project: host.project, path } });
      } catch (err) {
        host.fail(why(err, `Could not show ${baseName(path)}`));
      }
    },
  };
}

/** Copies the file's or folder's name, as text. */
export function copyNameItem(
  host: FileHost,
  path: string,
  copy = (text: string) => navigator.clipboard.writeText(text),
): MenuItem {
  return {
    label: "Copy name",
    run: async () => {
      try {
        await copy(baseName(path));
      } catch {
        host.fail("Could not copy");
      }
    },
  };
}

/**
 * The `.gitignore` line for `path`: anchored at the project folder, a folder
 * with a trailing slash. Null for a name with a line break, which would add
 * lines of its own (`x` and `*`).
 */
export function ignoreLine(path: string, dir: boolean): string | null {
  if (/[\r\n]/.test(path)) return null;
  path = path.replace(/\/$/, "");
  const escaped = path.replace(/[\\*?[\]!#]/g, (c) => `\\${c}`).replace(/^ | $/g, (c) => `\\${c}`);
  return `/${escaped}${dir ? "/" : ""}`;
}

/** `text` with `line` added at its end, on a line of its own; unchanged when it has that line. */
export function withLine(text: string, line: string): string {
  if (text.split(/\r?\n/).includes(line)) return text;
  if (text === "" || text.endsWith("\n")) return `${text}${line}\n`;
  return `${text}\n${line}\n`;
}

/** Adds `path` to the project's `.gitignore`, making the file when there is none. */
export async function addToGitignore(host: FileHost, path: string, dir: boolean): Promise<void> {
  const { transport, project } = host;
  try {
    let text = "";
    let mtime: number | null = null;
    try {
      const file = await transport.call({ method: "fs.read_file", params: { project, path: ".gitignore" } });
      if (file.data.body.kind !== "text") throw new Error(".gitignore is not a text file");
      text = file.data.body.text;
      mtime = file.data.mtime_ms;
    } catch (err) {
      if (!(err instanceof CoreError && err.code === "not_found")) throw err;
    }
    const line = ignoreLine(path, dir);
    if (line === null) throw new Error("its name has a line break");
    const next = withLine(text, line);
    if (next === text) return;
    await transport.call({
      method: "fs.write_file",
      params: { project, path: ".gitignore", text: next, expected_mtime_ms: mtime },
    });
  } catch (err) {
    host.fail(why(err, "Could not add it to .gitignore"));
  }
}

/** Add to .gitignore, for a file or folder git does not track yet. */
export function ignoreItem(host: FileHost, path: string, dir: boolean): MenuItem {
  return { label: "Add to .gitignore", run: () => addToGitignore(host, path, dir) };
}
