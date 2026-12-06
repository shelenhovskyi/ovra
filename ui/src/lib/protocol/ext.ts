// Mirrors crates/core/src/protocol/ext.rs (ADR 0031, docs/specs/extensions.md).

import type { ProjectId } from "./projects";
import type { TerminalId, TermSize } from "./terminals";

/**
 * `ready`: its files are the ones the person added. `changed`: they changed
 * since, or Ovra never added it; it stays off until added again.
 * `unreadable`: its folder cannot be read; `problem` says why.
 */
export type ExtState = "ready" | "changed" | "unreadable";

/** One extension in Ovra's extensions folder. */
export type ExtRow = {
  id: string;
  name: string;
  version: string;
  /** The extension's own words, shown apart from `sentences`. */
  description: string;
  /** What it brings, in Ovra's words built from its manifest. */
  sentences: string[];
  /** Whether its switch is on; never for one that is not `ready`. */
  on: boolean;
  /** Whether it is off in the project `ext.list` asked for. */
  off_here: boolean;
  state: ExtState;
  /** It brings programs (language servers, formatters, linters, a background run) and there is no sandbox now: they run only with `unsandboxed`. */
  needs_sandbox: boolean;
  /** "Run without the sandbox", as the person set it. */
  unsandboxed: boolean;
  /** Why its screens open nowhere here: `app`, headless mode; `not_here`, the app on a system not checked yet. Only for one that brings screens. */
  screens_off?: "app" | "not_here";
  problem?: string;
  /** Its settings form; left out when it has none. */
  settings?: ExtSetting[];
  /** What its background command gets and where it may send it; only for one that brings one. */
  background?: ExtBackground;
  /** A task's agent made it and tries it live; on only in that task's project. */
  draft?: boolean;
};

/** An event a background command runs on. */
export type ExtEventName = "file.saved" | "task.started" | "task.ended";

/** An extension's background command: the events it runs on and the hosts it may reach. */
export type ExtBackground = { events: ExtEventName[]; hosts: string[] };

/** One field of an extension's settings form; `value` is the person's, else the default, else null. */
export type ExtSetting = {
  key: string;
  title: string;
  type: "text" | "number" | "switch" | "choice";
  /** The choices of a `choice` field. */
  choices?: string[];
  value: string | number | boolean | null;
};

/** A palette command an extension brings; pass `ext`, `index` and `line` to `ext.run`. */
export type ExtCommand = {
  ext: string;
  index: number;
  /** The extension's name first: "CSV table: Build". */
  title: string;
  /** What it runs, as the person would type it. */
  line: string;
};

/** A screen an extension offers for a file; `title` names it in the file's switch. */
export type ExtViewer = { ext: string; title: string };

/** One finding of a linter in the file it checked. Lines and columns count from 1. */
export type ExtDiagnostic = {
  line: number;
  /** In characters; null for the whole line. */
  column: number | null;
  end_line: number | null;
  end_column: number | null;
  severity: "error" | "warning" | "info";
  message: string;
  /** The linter's name. */
  source: string;
  /** The rule, when the linter names one. */
  code: string | null;
};

/** A folder the person picked, as `ext.add` would take it. */
export type ExtInspected = {
  id: string;
  name: string;
  version: string;
  description: string;
  sentences: string[];
  /** Pass back to `ext.add`. */
  hash: string;
  /** The version it replaces, when one with its id was added before. */
  replaces?: string;
  /** Whether the person must read the sentences and press Add; when false, add at once. */
  asks: boolean;
  /** As `ExtRow.needs_sandbox`: the Add sheet offers "Run without the sandbox". */
  needs_sandbox: boolean;
  /** As `ExtRow.background`. */
  background?: ExtBackground;
};

export type ExtRequest =
  | { method: "ext.list"; params: { project?: ProjectId } }
  /** Reads the folder (an absolute path) without copying it. */
  | { method: "ext.inspect"; params: { folder: string } }
  /**
   * `hash` is the one `ext.inspect` showed; a folder that changed since is refused (`conflict`).
   * `unsandboxed`: "Run without the sandbox" as set at Add; an update that brings nothing more keeps the earlier choice.
   */
  | { method: "ext.add"; params: { folder: string; hash: string; unsandboxed?: boolean } }
  | { method: "ext.remove"; params: { id: string } }
  | { method: "ext.undo_remove"; params: { id: string } }
  /** The row's switch; only for a `ready` one. */
  | { method: "ext.set"; params: { id: string; on: boolean } }
  /** "Off in this project", inverted: `on` is whether it is on in `project`. */
  | { method: "ext.set_here"; params: { id: string; project: ProjectId; on: boolean } }
  /** "Run without the sandbox": whether its programs may run where there is no sandbox; only for a `ready` one. */
  | { method: "ext.set_unsandboxed"; params: { id: string; on: boolean } }
  /**
   * Formats the shown `text` of `path` with the first formatter installed for it; null when none is known for it.
   * `not_found` names one known but not installed and its install line; `forbidden` for an untrusted project,
   * `unavailable` for an extension's formatter without the sandbox and without "Run without the sandbox".
   */
  | { method: "ext.format"; params: { project: ProjectId; path: string; text: string } }
  /** What every linter installed for `path` reports about the shown `text`; none when untrusted. */
  | { method: "ext.lint"; params: { project: ProjectId; path: string; text: string } }
  /** The screens extensions on in `project` offer for `path`; none where screens are not offered. */
  | { method: "ext.viewers"; params: { project: ProjectId; path: string } }
  /** The palette commands of the extensions on in `project`; none when untrusted. */
  | { method: "ext.commands"; params: { project: ProjectId } }
  /**
   * Runs command `index` of `ext` in a new terminal of `project` (no shell, in the project's folder).
   * `line` is the one the palette showed; one that differs now is refused (`conflict`).
   */
  | {
      method: "ext.run";
      params: { project: ProjectId; ext: string; index: number; line: string; size: TermSize };
    }
  /** Sets a settings field; a value that does not fit it is refused. Only for a `ready` one. */
  | { method: "ext.set_setting"; params: { id: string; key: string; value: string | number | boolean } };

export type ExtResponse =
  | { type: "ext.list"; data: ExtRow[] }
  | { type: "ext.inspected"; data: ExtInspected }
  | { type: "ext.formatted"; data: string | null }
  | { type: "ext.linted"; data: ExtDiagnostic[] }
  | { type: "ext.viewers"; data: ExtViewer[] }
  | { type: "ext.commands"; data: ExtCommand[] };

export type ExtEvent = { type: "ext.changed" };

export type ExtResponseFor<M extends ExtRequest["method"]> = M extends "ext.list"
  ? Extract<ExtResponse, { type: "ext.list" }>
  : M extends "ext.inspect"
    ? Extract<ExtResponse, { type: "ext.inspected" }>
    : M extends "ext.format"
      ? Extract<ExtResponse, { type: "ext.formatted" }>
      : M extends "ext.lint"
        ? Extract<ExtResponse, { type: "ext.linted" }>
        : M extends "ext.viewers"
          ? Extract<ExtResponse, { type: "ext.viewers" }>
          : M extends "ext.commands"
            ? Extract<ExtResponse, { type: "ext.commands" }>
            : M extends "ext.run"
              ? { type: "terminals.opened"; data: { id: TerminalId } }
              : { type: "ok" };
