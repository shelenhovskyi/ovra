// Quick look at a file from a conversation (owner, 2026-12-06): while the
// side is closed and the conversation is the only thing in the centre, a
// file link opens the file over the conversation instead of pushing the side
// open; Space or Esc closes it, "Open beside" opens it in the side as a link
// does while the side is open. With the side open, links open beside as
// before.
// Pictures and videos an agent looked at page with ← and → (owner,
// 2026-12-08): the look holds the whole conversation's list, in order.

import type { FileContent, FilePart, ProjectId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import type { Workspace } from "../shell/workspace.svelte";

/** A file shown over the conversation. */
export type Peek = {
  /** Project-relative path, for the heading. */
  path: string;
  /** The line the link points at, 1-based. */
  line: number | null;
  /** Reads the file as it is now: the project's own, or the task's copy's. */
  read: () => Promise<FileContent>;
  /** A video, played in the look: its parts, read in turn from byte `offset` on (`fs.read_part`); `read` goes unused. */
  video?: (offset: number) => Promise<FilePart>;
  /** The project whose own file this is (not a task's copy of it): it opens in another app, shows in Finder, copies as a file and drags out. */
  project?: ProjectId;
  /** Opens the file in the side, as the link does while the side is open; none for a picture with no file to open (what an agent looked at). */
  beside?: () => void;
  /** A file outside the project (`path` is absolute): opens in its own app, or shows in the file manager. */
  outside?: { open: () => Promise<unknown>; reveal: () => Promise<unknown> };
};

class Peeking {
  /** What the look pages through: one file, or what an agent looked at, in order. */
  list = $state.raw<Peek[]>([]);
  /** The one shown, in `list`. */
  at = $state(0);

  get shown(): Peek | null {
    return this.list[this.at] ?? null;
  }

  /** Shows `peek` alone. */
  show(peek: Peek): void {
    this.list = [peek];
    this.at = 0;
  }

  /** Shows `list` from `at`: ← and → page through it. */
  showAll(list: Peek[], at: number): void {
    this.list = list;
    this.at = Math.max(0, Math.min(at, list.length - 1));
  }

  /** The one before (-1) or after (1), stopping at either end. */
  move(by: -1 | 1): void {
    this.at = Math.max(0, Math.min(this.at + by, this.list.length - 1));
  }

  close(): void {
    this.list = [];
    this.at = 0;
  }

  /** Opens the shown file in the side and closes the look. */
  openBeside(): void {
    const peek = this.shown;
    this.close();
    peek?.beside?.();
  }
}

export const peeking = new Peeking();

/** Whether a file link should open over the conversation: the side is closed, so opening it would shift the window. */
export function peeks(workspace: Pick<Workspace, "side">): boolean {
  return !workspace.side.open;
}

/**
 * A link outside the project (an agent's note in a temporary folder, a
 * folder it made on purpose, a file anywhere on the computer; owner,
 * 2026-12-09): a file has no place beside, so it shows over the
 * conversation, with its own app and the file manager a press away; a
 * folder shows in the file manager. What the core refuses (keys, Ovra's
 * own data) shows over the conversation with the reason.
 */
export function peekOutside(transport: Pick<Transport, "call">, path: string, line: number | null): void {
  const ask = () => transport.call({ method: "fs.read_outside", params: { path } });
  let first: ReturnType<typeof ask> | null = ask();
  const reveal = () => transport.call({ method: "open.reveal_outside", params: { path } });
  const read = async () => {
    const answer = await (first ?? ask());
    first = null;
    if (answer.type !== "fs.file") throw new Error("a folder");
    return answer.data;
  };
  void first
    .then(
      (answer) => answer.type === "fs.dir",
      () => false,
    )
    .then((folder) => {
      if (folder) void reveal().catch(() => {});
      else
        peeking.show({
          path,
          line,
          read,
          outside: { open: () => transport.call({ method: "open.default_outside", params: { path } }), reveal },
        });
    });
}

/** A video by its name: the types `fs.read_part` reads. */
const VIDEO = /\.(mp4|m4v|mov|webm)$/i;

/**
 * How the look plays `peek`: the parts its opener gave, else, for any video
 * file linked in a conversation (round 13, 6A), the project's file (or the
 * file outside it) read in parts; none for what is no video.
 */
export function videoOf(
  peek: Peek,
  transport: Pick<Transport, "call">,
  project: ProjectId | null,
): ((offset: number) => Promise<FilePart>) | undefined {
  if (peek.video) return peek.video;
  if (!VIDEO.test(peek.path)) return undefined;
  const path = peek.path;
  if (peek.outside)
    return async (offset) => (await transport.call({ method: "fs.read_part", params: { path, offset } })).data;
  if (!project) return undefined;
  return async (offset) => (await transport.call({ method: "fs.read_part", params: { project, path, offset } })).data;
}
