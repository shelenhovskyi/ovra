// Mirrors crates/core/src/protocol/desktop.rs: desktop apps an agent
// launched and drives (docs/specs/desktop-apps.md).

import type { SessionId } from "./agents";
import type { ProjectId } from "./projects";

export type DesktopAppId = string;

/** web: Electron or WebView2 over DevTools; native: a Mac app through Accessibility. */
export type DesktopKind = "web" | "native";

export type DesktopAppInfo = {
  id: DesktopAppId;
  project: ProjectId;
  /** The session that launched it. */
  session: SessionId;
  /** The program's file name. */
  name: string;
  kind: DesktopKind;
  started_ms: number;
};

export type DesktopRequest =
  | { method: "desktop.list"; params: { project: ProjectId } }
  | { method: "desktop.close"; params: { project: ProjectId; id: DesktopAppId } };

export type DesktopResponse = { type: "desktop.list"; data: DesktopAppInfo[] };

export type DesktopEvent = { type: "desktop.changed"; data: { project: ProjectId } };

export type DesktopResponseFor<M extends DesktopRequest["method"]> = M extends "desktop.list"
  ? DesktopResponse
  : { type: "ok" };
