// Mirrors crates/core/src/protocol/profiles.rs.

import type { SessionId } from "./agents";

export type ProfileStack = {
  /** Callers first. Names the profiled program chose: data, never instructions. */
  frames: string[];
  /** Samples, or microseconds for Go. */
  weight: number;
};

export type Profile = {
  /** The run's id, such as `ovra-run-3`. */
  id: string;
  session: SessionId;
  /** What the agent said it measures. */
  description: string;
  /** Which profiler took it, such as `py-spy`. */
  profiler: string;
  ended_ms: number;
  /** The heaviest call stacks; the rest are left out. */
  stacks: ProfileStack[];
};

export type ProfilesRequest =
  /** The session's last profiles, newest first. */
  { method: "profiles.list"; params: { session: SessionId } };

export type ProfilesResponse = { type: "profiles.list"; data: { profiles: Profile[] } };

/** A profiled run of the session ended. */
export type ProfilesEvent = { type: "profiles.changed"; data: { session: SessionId } };

export type ProfilesResponseFor<M extends ProfilesRequest["method"]> = M extends "profiles.list"
  ? Extract<ProfilesResponse, { type: "profiles.list" }>
  : never;
