// Where Skills and instructions reads and writes: the project's files
// (`fs.*`), or the files of the Claude account the project's sessions run
// with (`catalog.*_personal`, `~/.claude`). Only the person writes, on their
// press; every write checks the file's time, and `create` never overwrites.

import type { ProjectId } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import { readText, writeText } from "./teach";

export type Scope = "project" | "personal";

export type Read = { text: string; mtime: number };

export type Files = {
  scope: Scope;
  /** The file's text and time; null when it is missing. */
  read(path: string): Promise<Read | null>;
  /** Refused (`conflict`) when the file changed since `mtime` (null: it was missing). */
  write(path: string, text: string, mtime: number | null): Promise<void>;
  /** A new file; refused (`conflict`) when it is there already. */
  create(path: string, text: string): Promise<void>;
};

export function projectFiles(transport: Transport, project: ProjectId): Files {
  return {
    scope: "project",
    read: (path) => readText(transport, project, path),
    write: (path, text, mtime) => writeText(transport, project, path, text, mtime),
    async create(path, text) {
      await transport.call({ method: "fs.create", params: { project, path, dir: false } });
      const made = await readText(transport, project, path);
      await writeText(transport, project, path, text, made?.mtime ?? null);
    },
  };
}

export function personalFiles(transport: Transport, project: ProjectId): Files {
  const write = async (path: string, text: string, mtime: number | null, create: boolean) => {
    await transport.call({
      method: "catalog.write_personal",
      params: { project, path, text, expected_mtime_ms: mtime, create },
    });
  };
  return {
    scope: "personal",
    async read(path) {
      try {
        const reply = await transport.call({ method: "catalog.read_personal", params: { project, path } });
        const body = reply.data.body;
        if (body.kind !== "text") throw new Error(`${path} is not a text file.`);
        return { text: body.text, mtime: reply.data.mtime_ms };
      } catch (err) {
        if (err instanceof CoreError && err.error.code === "not_found") return null;
        throw err;
      }
    },
    write: (path, text, mtime) => write(path, text, mtime, false),
    create: (path, text) => write(path, text, null, true),
  };
}
