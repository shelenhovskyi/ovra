// Mirrors crates/core/src/protocol/tunnels.rs: public links to the
// project's dev servers, shown with Stop in the Preview tab
// (docs/specs/tunnels.md).

import type { SessionId } from "./agents";
import type { ProjectId } from "./projects";
import type { ServerId } from "./servers";

export type TunnelId = string;

export type TunnelInfo = {
  id: TunnelId;
  project: ProjectId;
  server: ServerId;
  /** The server's name in `.ovra/servers.json`. */
  name: string;
  /** The public `https://` address. */
  url: string;
  /** The session that opened it. */
  session: SessionId;
  opened_ms: number;
};

export type TunnelsRequest =
  | { method: "tunnels.list"; params: { project: ProjectId } }
  | { method: "tunnels.close"; params: { project: ProjectId; id: TunnelId } };

export type TunnelsResponse = { type: "tunnels.list"; data: TunnelInfo[] };

export type TunnelsEvent = { type: "tunnels.changed"; data: { project: ProjectId } };

export type TunnelsResponseFor<M extends TunnelsRequest["method"]> = M extends "tunnels.list"
  ? TunnelsResponse
  : { type: "ok" };
