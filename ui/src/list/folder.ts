// The folder a project sits in, by name: the project block's second line
// (owner, 2026-12-07) tells two projects of one name apart without a path.

/** The name of the folder that holds `root`: "/" for a folder at the top, the root itself for "/". */
export function folderOf(root: string): string {
  const parts = root.split(/[/\\]+/).filter((p) => p !== "");
  if (parts.length >= 2) return parts[parts.length - 2] ?? root;
  return parts.length === 1 && root.startsWith("/") ? "/" : root;
}
