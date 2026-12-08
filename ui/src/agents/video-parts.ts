// How a video an agent made is read to play it over the conversation
// (owner, 2026-12-08): a file in the project, the task's copy in it
// included, or in a temporary folder, read in parts by the core
// (`fs.read_part`). Anywhere else it is not read.

import type { FilePart, ProjectId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { inTemp } from "./links";

/** The parts of the video at `path` (relative to the session's folder `root`, or absolute), or null where none can be read. */
export function videoParts(
  transport: Pick<Transport, "call">,
  project: { id: ProjectId; root: string } | null,
  root: string | null,
  path: string,
): ((offset: number) => Promise<FilePart>) | null {
  const full = path.startsWith("/") ? path : root ? `${root}/${path}` : null;
  if (!full || full.split("/").includes("..")) return null;
  if (project && full.startsWith(`${project.root}/`)) {
    const inside = full.slice(project.root.length + 1);
    return async (offset) =>
      (await transport.call({ method: "fs.read_part", params: { project: project.id, path: inside, offset } })).data;
  }
  if (inTemp(full))
    return async (offset) => (await transport.call({ method: "fs.read_part", params: { path: full, offset } })).data;
  return null;
}
