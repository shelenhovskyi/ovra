import type { SessionId } from "./agents";
import type { ProjectId } from "./projects";

export type FsRequest =
  | { method: "fs.list_dir"; params: { project: ProjectId; path: string; session?: SessionId } }
  | { method: "fs.read_file"; params: { project: ProjectId; path: string; session?: SessionId } }
  /**
   * A file outside every project, read-only, by its absolute path or one
   * starting `~/`: a link the person pressed. A folder answers `fs.dir` with
   * no entries. `forbidden` for keys, passwords, logins and Ovra's own data.
   */
  | { method: "fs.read_outside"; params: { path: string } }
  /**
   * Up to 4 MiB (MAX_PART in Rust) of a video from byte `offset` on, to play
   * it: a project's file, or with no `project` an absolute path where
   * `fs.read_outside` reads one. `bad_request` for anything but a video.
   */
  | { method: "fs.read_part"; params: { project?: ProjectId | null; path: string; offset: number } }
  /**
   * Every non-ignored file (sorted, symlinks included, no dirs), a page at a
   * time. Keep it fresh with `fs.files_changed`; restart if `version` changes
   * between pages. `limit` defaults to and is capped at 50,000 (MAX_FILES_PAGE in Rust).
   */
  | {
      method: "fs.list_files";
      params: { project: ProjectId; offset?: number; limit?: number | null; session?: SessionId };
    }
  | {
      method: "fs.write_file";
      params: { project: ProjectId; path: string; text: string; expected_mtime_ms: number | null };
    }
  /**
   * The next four answer `{ type: "ok" }`. None takes the root or anything in
   * a `.git` folder. `fs.create` makes an empty file (or folder with `dir`)
   * and missing parents; `conflict` if `path` exists.
   */
  | { method: "fs.create"; params: { project: ProjectId; path: string; dir?: boolean } }
  /** Renames or moves; missing parents of `to` are made; `conflict` if `to` exists. */
  | { method: "fs.rename"; params: { project: ProjectId; from: string; to: string } }
  /** Copies a file or folder to `to`, which must not exist; links stay links. */
  | { method: "fs.copy"; params: { project: ProjectId; from: string; to: string } }
  /** Moves to the system trash, in order, stopping at the first failure. */
  | { method: "fs.trash"; params: { project: ProjectId; paths: string[] } };

export type EntryKind = "file" | "dir" | "symlink";

export type GitStatus = "modified" | "added" | "deleted" | "renamed" | "untracked" | "conflicted";

/**
 * Listings are dirs first, then natural order by name. Tracked files deleted
 * from disk are listed with `git: "deleted"`. `renamed_from` is the old
 * project-relative path of a `renamed` entry, absent otherwise.
 */
export type DirEntry = {
  name: string;
  kind: EntryKind;
  ignored: boolean;
  git: GitStatus | null;
  renamed_from?: string;
};

export type DirListing = { path: string; entries: DirEntry[] };

export type FileBody =
  | { kind: "text"; text: string }
  | { kind: "binary"; mime: string; base64: string }
  | { kind: "too_large" };

export type FileContent = { path: string; size: number; mtime_ms: number; body: FileBody };

export type FsResponse =
  | { type: "fs.dir"; data: DirListing }
  | { type: "fs.file"; data: FileContent }
  | { type: "fs.written"; data: { mtime_ms: number } }
  | { type: "fs.files"; data: FileList }
  | { type: "fs.part"; data: FilePart };

/** A part of a video or picture (`fs.read_part`): its bytes from the offset asked for, and the whole file's size and type. */
export type FilePart = { size: number; mime: string; base64: string };

/**
 * One page of `fs.list_files`; `total` counts the whole project. `version` 0
 * means the project is still being indexed: list again on the next
 * `fs.files_changed`, which arrives once indexing ends.
 */
export type FileList = { paths: string[]; total: number; version: number };

export type FsEvent =
  | { type: "fs.changed"; data: { project: ProjectId; paths: string[] } }
  | { type: "fs.git_changed"; data: { project: ProjectId } }
  | {
      type: "fs.files_changed";
      data: { project: ProjectId; added: string[]; removed: string[]; version: number };
    }
  /**
   * The OS limit on file watches was reached: `unwatched` folders are
   * rescanned every few seconds instead of watched. `0`: all watched again.
   */
  | { type: "fs.watch_limited"; data: { project: ProjectId; unwatched: number } };
