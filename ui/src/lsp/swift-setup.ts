// Swift in an Xcode project: sourcekit-lsp learns each file's compiler
// arguments from a build server (xcode-build-server) that `buildServer.json`
// at the project's root describes. Without one, or with one left from an
// older layout (its workspace is gone), every module reads as "No such
// module" and nothing can be followed. A Swift package needs none:
// sourcekit-lsp finds a Package.swift below the root by itself.

import type { ProjectId } from "../lib/protocol";
import type { Transport } from "../lib/transport";

const CONFIG = "buildServer.json";

/** A name safe in a shell command line as it is, or quoted. */
function quoted(name: string): string {
  return /^[\w.@%+=:,/-]+$/.test(name) ? name : `'${name.replaceAll("'", "'\\''")}'`;
}

/**
 * Whether `config` (the text of buildServer.json) still points at something
 * in the project: an Xcode one names its workspace by absolute path, which
 * must be under `root` and exist among `names` (the root's entries). One
 * that names a place outside the project is taken as it is.
 */
export function configHolds(config: string, root: string, names: ReadonlySet<string>): boolean {
  let parsed: unknown;
  try {
    parsed = JSON.parse(config);
  } catch {
    return false;
  }
  if (!parsed || typeof parsed !== "object") return false;
  const workspace = (parsed as { workspace?: unknown }).workspace;
  if (typeof workspace !== "string") return true;
  const prefix = `${root.replace(/\/+$/, "")}/`;
  if (!workspace.startsWith(prefix)) return true;
  const first = workspace.slice(prefix.length).split("/")[0] ?? "";
  return names.has(first);
}

/**
 * The command that sets up a build server for the Xcode project at the
 * root of `project`, or null when it needs none (no Xcode project, or a
 * buildServer.json that still holds). The scheme is taken to be named as
 * the project, as Xcode names the one it makes.
 */
export async function swiftSetup(transport: Transport, project: ProjectId, root: string): Promise<string | null> {
  const { data } = await transport.call({ method: "fs.list_dir", params: { project, path: "" } });
  const names = new Set(data.entries.map((e) => e.name));
  const dirs = data.entries.filter((e) => e.kind === "dir").map((e) => e.name);
  const workspace = dirs.find((n) => n.endsWith(".xcworkspace"));
  const xcode = workspace ?? dirs.find((n) => n.endsWith(".xcodeproj"));
  if (!xcode) return null;
  if (names.has(CONFIG)) {
    try {
      const { data: file } = await transport.call({ method: "fs.read_file", params: { project, path: CONFIG } });
      if (file.body.kind === "text" && configHolds(file.body.text, root, names)) return null;
    } catch {
      // Unreadable: written afresh.
    }
  }
  const scheme = xcode.replace(/\.(xcworkspace|xcodeproj)$/, "");
  const flag = workspace ? "-workspace" : "-project";
  return `command -v xcode-build-server >/dev/null || brew install xcode-build-server; xcode-build-server config ${flag} ${quoted(xcode)} -scheme ${quoted(scheme)}`;
}
