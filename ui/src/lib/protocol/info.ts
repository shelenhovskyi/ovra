export type InfoRequest = { method: "info.get" } | { method: "info.backups" } | { method: "info.show_backups" };

/** Ovra's daily copies of its database. */
export type BackupState = { on: boolean; last_ms?: number };

export type CoreInfo = { name: string; version: string; mode: string };

export type InfoResponse = { type: "info"; data: CoreInfo } | { type: "info.backups"; data: BackupState };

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
  : Extract<InfoResponse, { type: "info.backups" }>;
