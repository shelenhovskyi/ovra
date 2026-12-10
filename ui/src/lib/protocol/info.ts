import type { Project, ProjectId } from "./projects";

export type InfoRequest =
  | { method: "info.get" }
  | { method: "info.backups" }
  | { method: "info.show_backups" }
  /** Writes an export of everything to the exports folder, with the UI's preferences by key. */
  | { method: "info.export"; params: { ui: Record<string, string> } }
  | { method: "info.show_exports" }
  /** Keeps `data` (an export file, standard base64) to import. */
  | { method: "info.receive_import"; params: { data: string } }
  /** Makes a backup, then adds what the kept export holds and this Ovra lacks. */
  | { method: "info.import"; params: { name: string } };

/** Ovra's daily copies of its database. */
export type BackupState = { on: boolean; last_ms?: number };

export type CoreInfo = { name: string; version: string; mode: string };

/** What an import added; `missing` are those whose folder is not on this computer. */
export type Imported = { added: Project[]; missing: ProjectId[]; ui: Record<string, string> };

export type InfoResponse =
  | { type: "info"; data: CoreInfo }
  | { type: "info.backups"; data: BackupState }
  | { type: "info.exported"; data: { name: string } }
  | { type: "info.import_ready"; data: { name: string } }
  | { type: "info.imported"; data: Imported };

/**
 * `info.resync`: the client fell behind and missed `skipped` events, so
 * every panel reloads what it shows.
 */
export type InfoEvent =
  | { type: "info.ready" }
  | { type: "info.resync"; data: { skipped: number } }
  | { type: "info.backups"; data: BackupState };

/** What each `info.*` method answers. */
export type InfoResponseFor<M extends InfoRequest["method"]> = M extends "info.get"
  ? Extract<InfoResponse, { type: "info" }>
  : M extends "info.export"
    ? Extract<InfoResponse, { type: "info.exported" }>
    : M extends "info.receive_import"
      ? Extract<InfoResponse, { type: "info.import_ready" }>
      : M extends "info.import"
        ? Extract<InfoResponse, { type: "info.imported" }>
        : M extends "info.show_exports"
          ? { type: "ok" }
          : Extract<InfoResponse, { type: "info.backups" }>;
