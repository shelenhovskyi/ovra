// Mirrors crates/core/src/protocol/net.rs: a task's network requests
// (docs/specs/network-tab.md). Hosts and paths are what project code sent.

import type { SessionId } from "./agents";
import type { ProjectId } from "./projects";

export type NetFrom = "proxy" | "browser";

export interface NetRequest {
  /** Numbered across all tasks, from 1, in the order Ovra saw them end. */
  id: number;
  at_ms: number;
  session: SessionId;
  from: NetFrom;
  /** Absent for a tunnel Ovra does not look into (HTTPS). */
  method?: string;
  host: string;
  port: number;
  path?: string;
  status?: number;
  sent?: number;
  received?: number;
  ms?: number;
  /** Why it failed: refused, unreachable, cut off. */
  error?: string;
}

export interface NetPage {
  requests: NetRequest[];
  /** The `since` that continues after this page. */
  next: number;
}

export type NetRequestMsg = {
  method: "net.requests";
  params: { project: ProjectId; session?: SessionId | null; since?: number | null };
};

export type NetResponse = { type: "net.page"; data: NetPage };
