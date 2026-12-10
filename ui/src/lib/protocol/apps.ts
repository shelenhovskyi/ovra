// Mirrors crates/core/src/protocol/apps.rs: a tool server's own screen in
// the task conversation (MCP Apps, docs/specs/mcp-apps.md, ADR 0041).

import type { SessionId } from "./agents";

export type ScreenId = string;

export type Screen = {
  id: ScreenId;
  session: SessionId;
  /** The agent's tool call it belongs under. */
  tool_use_id: string;
  /** The server's name in `.mcp.json`. */
  server: string;
  tool: string;
  /** Its page: `http://localhost:<port>/<token>`. */
  url: string;
  /** The session's network is limited: it runs only after the person's press. */
  ask_first: boolean;
  /** The `https` hosts its page may reach, as Ovra kept them. */
  hosts: string[];
  /** Its session's servers stopped: its calls fail. */
  closed: boolean;
};

export type ScreenData = {
  input: unknown;
  /** With `structuredContent`; null if it was too large to pass on. */
  result: unknown | null;
};

export type AppsRequest =
  | { method: "apps.list"; params: { session: SessionId } }
  | { method: "apps.data"; params: { session: SessionId; screen: ScreenId } }
  | {
      method: "apps.call";
      params: { session: SessionId; screen: ScreenId; method: string; params: unknown };
    };

export type AppsResponse =
  | { type: "apps.list"; data: Screen[] }
  | { type: "apps.data"; data: ScreenData }
  | { type: "apps.called"; data: unknown };

export type AppsEvent = { type: "apps.shown"; data: Screen } | { type: "apps.closed"; data: { session: SessionId } };

type AppsAnswers = {
  "apps.list": Extract<AppsResponse, { type: "apps.list" }>;
  "apps.data": Extract<AppsResponse, { type: "apps.data" }>;
  "apps.call": Extract<AppsResponse, { type: "apps.called" }>;
};

export type AppsResponseFor<M extends AppsRequest["method"]> = AppsAnswers[M];
