// Mirrors crates/core/src/protocol/db.rs: the work dir's databases in the
// Data tab (docs/specs/databases.md).

import type { SessionId } from "./agents";
import type { ProjectId } from "./projects";

/** `env:DATABASE_URL`, `compose:db` or `file:prisma/dev.db`. */
export type DbId = string;

export type DbKind = "postgres" | "mysql" | "sqlite";

export type DbInfo = {
  id: DbId;
  kind: DbKind;
  /** Without the password. */
  display: string;
  /** On this computer; a remote one asks the person before agents use it. */
  local: boolean;
  /** The client program this computer lacks, such as psql. */
  missing?: string;
};

export type DbRows = {
  columns: string[];
  /** `null` is SQL NULL. */
  rows: (string | null)[][];
  truncated?: boolean;
  changed?: number;
};

export type SnapshotId = string;

export type DbSnapshot = {
  id: SnapshotId;
  db: DbId;
  label?: string;
  at_ms: number;
  bytes: number;
  /** Ovra took it before a schema change. */
  auto?: boolean;
};

export type DbWho = { kind: "person" } | { kind: "agent"; session: SessionId };

export type DbAction = "read" | "change" | "snapshot" | "restore";

export type DbEntry = {
  n: number;
  at_ms: number;
  who: DbWho;
  db: DbId;
  action: DbAction;
  text: string;
  rows?: DbRows;
  error?: string;
  snapshot?: SnapshotId;
};

/** Both newest first. */
export type DbHistory = { entries: DbEntry[]; snapshots: DbSnapshot[] };

type Where = { project: ProjectId; session?: SessionId | null };

export type DbRequest =
  | { method: "db.list"; params: Where }
  | { method: "db.history"; params: Where }
  | { method: "db.run"; params: Where & { db: DbId; sql: string } }
  | { method: "db.restore"; params: Where & { snapshot: SnapshotId } };

export type DbResponse =
  | { type: "db.list"; data: DbInfo[] }
  | { type: "db.history"; data: DbHistory }
  | { type: "db.rows"; data: DbRows };

export type DbEvent = { type: "db.changed"; data: { project: ProjectId; session?: SessionId } };

export type DbResponseFor<M extends DbRequest["method"]> = M extends "db.list"
  ? Extract<DbResponse, { type: "db.list" }>
  : M extends "db.history"
    ? Extract<DbResponse, { type: "db.history" }>
    : M extends "db.run"
      ? Extract<DbResponse, { type: "db.rows" }>
      : { type: "ok" };
